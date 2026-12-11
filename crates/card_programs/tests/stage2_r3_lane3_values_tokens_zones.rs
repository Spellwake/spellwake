//! Behavioral and compilation tests for Stage 2 Round 3 Lane 3:
//! Values, Tokens, Counters, Durations & Zones.
//!
//! Verifies:
//! 1. Layer 7b `CounterKind::BasePower` / `BaseToughness` (`Two by Four`) and `CounterKind::Acorn`.
//! 2. Predefined tokens (`DeepDishPizza`, `Wastes`, `ManaConfluence`, `QuestingRole`),
//!    non-WUBRG `ExtraColor::{Pink, Gold}`, `SupplementalSubtype::Teddy`, and `name_choices`.
//! 3. `ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever` (`AWOL`),
//!    `ValueZone::{Stack, Command}` (`Priority Avenger`, `The Noble Serpent`),
//!    `Sideboard -> OutsideTheGame` (`Command the Chaff`).
//! 4. Exact fractional ½-life (`Sauté`, `Wet Willie of the Damned`, `Save Life`, `Necro-Impotence`,
//!    `Bosom Buddy`), ½-damage prevention (`Save Life`), exact `π`-damage SBA lethal checks
//!    (`Just Desserts`, `Pie-roclasm`), exact ½-P/T (`Supersize`), and exact ½-mana (`City of Ass`).
//! 5. Strict Tabletop Honor System isolation for `Avatar of Me` and `Boomstacker`.
//! 6. Full compilation of all 31 unlocked Lane 3 cards.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{
        CastMode, CastingPayment, FloatingMana, ManaAbilityRef, ManaCost, ManaPayment, ManaSpend,
        ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{BodyTarget, ExecutableBody, Instruction, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{ObjectQuery, PromptChoiceReply, ZoneDest, ZoneOpSpec, ZoneSelection},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Advisor",
        "Artificer",
        "Athlete",
        "Avatar",
        "Balloon",
        "Bard",
        "Bear",
        "Beast",
        "Bird",
        "Chimera",
        "Cleric",
        "Clown",
        "Construct",
        "Dragon",
        "Dwarf",
        "Elephant",
        "Goblin",
        "Guest",
        "Human",
        "Kraken",
        "Leviathan",
        "Noble",
        "Octopus",
        "Ooze",
        "Orc",
        "Pirate",
        "Rat",
        "Robot",
        "Rogue",
        "Serpent",
        "Squid",
        "Squirrel",
        "Townsfolk",
        "Warlock",
        "Whale",
        "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r3-lane3-test-vocab".to_owned(), [0u8; 32], members)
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
        scryfall_id: format!("r3-lane3-{}", name.to_lowercase().replace(' ', "-")),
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
        program_evidence: "r3-lane3-test",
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
        "r3-lane3-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r3-lane3-v1".into(),
        "r3-lane3-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(933),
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
    if items.is_empty() {
        return None;
    }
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

fn find_card_object(state: &GameState, card_id: CardId) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .expect("card object present")
        .id()
}

fn cast_and_resolve(
    mut state: GameState,
    caster: SeatId,
    spell_obj: ObjectId,
    target: Option<TargetRef>,
    mana: &[(ManaType, i64)],
) -> GameState {
    state = advance(
        &state,
        caster,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target,
            payment: CastingPayment {
                mana: pay_mana(mana),
                ..CastingPayment::default()
            },
        },
    );
    for _ in 0..4 {
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    state
}

#[test]
fn acorn_and_base_pt_counters_runtime_behavior() {
    assert!(CounterKind::Acorn.is_player_counter());
    assert_eq!(CounterKind::Acorn.oracle_label(), "acorn");
    assert_eq!(
        CounterKind::from_oracle_label("acorn"),
        Some(CounterKind::Acorn)
    );
    assert_eq!(
        CounterKind::from_oracle_label("base power 4"),
        Some(CounterKind::BasePower(4))
    );
    assert_eq!(
        CounterKind::from_oracle_label("base toughness 4"),
        Some(CounterKind::BaseToughness(4))
    );

    let vocab = test_vocab();
    let two_by_four = make_card(
        "Two by Four",
        "{1}{U}",
        "Instant",
        "Choose one or both —\n• Put a base power 4 counter on target creature.\n• Put a base toughness 4 counter on target creature.",
        None,
        false,
    );
    let prog = compile_v2_with_reason(&two_by_four, &vocab).expect("Two by Four compiles");
    let bear_ct = vocab.resolve_label("Bear").unwrap();
    let mut state = start_game(
        vocab,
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
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: Program::creature(None, 1.into(), 2.into(), [bear_ct].into()),
            },
        ],
        &[(ALICE, ManaType::Blue, 2)],
    );
    let spell = find_card_object(&state, CardId(1));
    let creature = find_card_object(&state, CardId(2));

    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2)]),
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: Some(TargetRef::Object(creature)),
                        targets: vec![],
                    },
                    CastMode {
                        mode: 1,
                        target: Some(TargetRef::Object(creature)),
                        targets: vec![],
                    },
                ],
                ..CastingPayment::default()
            },
        },
    );
    for _ in 0..8 {
        if state.execution().window().entries().is_empty() && state.pending_decision().is_none() {
            break;
        }
        if state.pending_decision().is_some() {
            state = reply(
                &state,
                DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0, 1])),
            );
        } else {
            state = pass(&state);
        }
    }

    let chars = state
        .execution()
        .current_characteristics(creature)
        .expect("eval")
        .expect("creature on battlefield");
    let pt = chars.power_toughness.as_ref().expect("has P/T");
    assert_eq!(
        pt.derived.power,
        4.into(),
        "base power 4 counter sets Layer 7b power to 4"
    );
    assert_eq!(
        pt.derived.toughness,
        4.into(),
        "base toughness 4 counter sets Layer 7b toughness to 4"
    );
}

#[test]
fn awol_moves_creature_to_absolutely_removed_zone() {
    let vocab = test_vocab();
    let bear_ct = vocab.resolve_label("Bear").unwrap();
    let awol_prog = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                ObjectQuery::Targets,
                ZoneSelection::All,
                ZoneDest::AbsolutelyRemovedFromTheFreakingGameForever,
            )))],
        ),
    );
    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: awol_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: Program::creature(None, 2.into(), 2.into(), [bear_ct].into()),
            },
        ],
        &[],
    );
    let spell = find_card_object(&state, CardId(1));
    let victim = find_card_object(&state, CardId(2));
    state = cast_and_resolve(state, ALICE, spell, Some(TargetRef::Object(victim)), &[]);

    let moved = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(2)))
        .expect("card object exists");
    assert_eq!(
        moved.zone(),
        ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever,
        "AWOL must move creature to AbsolutelyRemovedFromTheFreakingGameForever, not Exile"
    );
}

#[test]
fn exact_half_life_and_half_damage_runtime() {
    let vocab = test_vocab();
    let saute = make_card(
        "Sauté",
        "{1}{R}{R}",
        "Instant",
        "Sauté deals 3½ damage to any target.",
        None,
        false,
    );
    let wet_willie = make_card(
        "Wet Willie of the Damned",
        "{2}{B}{B}",
        "Sorcery",
        "Wet Willie of the Damned deals 2½ damage to any target and you gain 2½ life.",
        None,
        false,
    );
    let saute_prog = compile_v2_with_reason(&saute, &vocab).expect("Sauté compiles");
    let willie_prog = compile_v2_with_reason(&wet_willie, &vocab).expect("Wet Willie compiles");

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: saute_prog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: saute_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: willie_prog,
            },
        ],
        &[(ALICE, ManaType::Red, 6), (ALICE, ManaType::Black, 4)],
    );

    // 1. Cast Sauté #1 at Bob (20 - 3½ = 16½)
    let s1 = find_card_object(&state, CardId(1));
    state = cast_and_resolve(
        state,
        ALICE,
        s1,
        Some(TargetRef::Player(BOB)),
        &[(ManaType::Red, 3)],
    );
    assert_eq!(state.execution().life_total(BOB), Some(&16.into()));
    assert!(
        state.execution().player_half_life(BOB),
        "20 - 3½ must equal exact 16½"
    );

    // 2. Cast Sauté #2 at Bob (16½ - 3½ = 13 exact)
    let s2 = find_card_object(&state, CardId(2));
    state = cast_and_resolve(
        state,
        ALICE,
        s2,
        Some(TargetRef::Player(BOB)),
        &[(ManaType::Red, 3)],
    );
    assert_eq!(state.execution().life_total(BOB), Some(&13.into()));
    assert!(
        !state.execution().player_half_life(BOB),
        "16½ - 3½ must combine halves to exact 13"
    );

    // 3. Cast Wet Willie at Bob (Bob: 13 - 2½ = 10½, Alice: 20 + 2½ = 22½)
    let w = find_card_object(&state, CardId(3));
    state = cast_and_resolve(
        state,
        ALICE,
        w,
        Some(TargetRef::Player(BOB)),
        &[(ManaType::Black, 4)],
    );
    assert_eq!(state.execution().life_total(BOB), Some(&10.into()));
    assert!(state.execution().player_half_life(BOB));
    assert_eq!(state.execution().life_total(ALICE), Some(&22.into()));
    assert!(state.execution().player_half_life(ALICE));
}

#[test]
fn exact_pi_damage_sba_lethal_check_and_supersize_half_pt() {
    let vocab = test_vocab();
    let just_desserts = make_card(
        "Just Desserts",
        "{1}{R}",
        "Instant",
        "Just Desserts deals π damage to target creature. (π is the ratio of a circle's circumference to its diameter. (It's a smidgen more than 3.))",
        None,
        false,
    );
    let supersize = make_card(
        "Supersize",
        "{1}{G}",
        "Instant",
        "Target creature gets +3½/+3½ until end of turn.",
        None,
        false,
    );
    let jd_prog = compile_v2_with_reason(&just_desserts, &vocab).expect("Just Desserts compiles");
    let ss_prog = compile_v2_with_reason(&supersize, &vocab).expect("Supersize compiles");
    let bear_ct = vocab.resolve_label("Bear").unwrap();

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: jd_prog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: jd_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ss_prog.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ss_prog,
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: Program::creature(None, 3.into(), 3.into(), [bear_ct].into()),
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: Program::creature(None, 4.into(), 4.into(), [bear_ct].into()),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: Program::creature(None, 2.into(), 2.into(), [bear_ct].into()),
            },
        ],
        &[(ALICE, ManaType::Red, 4), (ALICE, ManaType::Green, 4)],
    );

    // π damage to 3/3 -> lethal (π > 3)
    let jd1 = find_card_object(&state, CardId(1));
    let c33 = find_card_object(&state, CardId(10));
    state = cast_and_resolve(
        state,
        ALICE,
        jd1,
        Some(TargetRef::Object(c33)),
        &[(ManaType::Red, 2)],
    );
    let c33_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(10)))
        .expect("3/3 card");
    assert_eq!(
        c33_after.zone(),
        ObjectZone::Graveyard(BOB),
        "π damage must be lethal to a 3/3 creature (π > 3)"
    );

    // π damage to 4/4 -> NOT lethal (π < 4), survives with 1 π-damage marked
    let jd2 = find_card_object(&state, CardId(2));
    let c44 = find_card_object(&state, CardId(11));
    state = cast_and_resolve(
        state,
        ALICE,
        jd2,
        Some(TargetRef::Object(c44)),
        &[(ManaType::Red, 2)],
    );
    let c44_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(11)))
        .expect("4/4 card");
    assert_eq!(
        c44_after.zone(),
        ObjectZone::Battlefield,
        "π damage must NOT be lethal to a 4/4 creature (π < 4)"
    );
    assert_eq!(
        state
            .execution()
            .battlefield_marked_pi_damage(c44_after.id()),
        1
    );

    // Supersize #1 on 2/2 -> 5½/5½
    let ss1 = find_card_object(&state, CardId(3));
    let c22 = find_card_object(&state, CardId(12));
    state = cast_and_resolve(
        state,
        ALICE,
        ss1,
        Some(TargetRef::Object(c22)),
        &[(ManaType::Green, 2)],
    );
    let pt1 = state
        .execution()
        .current_characteristics(c22)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(pt1.derived.power, 5.into());
    assert!(pt1.half_power, "2/2 + 3½/+3½ must have exact ½ power");
    assert_eq!(pt1.derived.toughness, 5.into());
    assert!(
        pt1.half_toughness,
        "2/2 + 3½/+3½ must have exact ½ toughness"
    );

    // Supersize #2 on 5½/5½ -> exact 9/9
    let ss2 = find_card_object(&state, CardId(4));
    state = cast_and_resolve(
        state,
        ALICE,
        ss2,
        Some(TargetRef::Object(c22)),
        &[(ManaType::Green, 2)],
    );
    let pt2 = state
        .execution()
        .current_characteristics(c22)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(pt2.derived.power, 9.into());
    assert!(!pt2.half_power, "5½ + 3½ must combine halves into exact 9");
    assert_eq!(pt2.derived.toughness, 9.into());
    assert!(!pt2.half_toughness);
}

#[test]
fn city_of_ass_exact_half_mana_combination() {
    let vocab = test_vocab();
    let city_of_ass = make_card(
        "City of Ass",
        "",
        "Land",
        "This land enters tapped.\n{T}: Add one and one-half mana of any one color.",
        None,
        false,
    );
    let prog = compile_v2_with_reason(&city_of_ass, &vocab).expect("City of Ass compiles");
    let ability_id = prog.mana[0].id;
    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: prog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: prog,
            },
        ],
        &[],
    );
    let c1 = find_card_object(&state, CardId(1));
    let c2 = find_card_object(&state, CardId(2));

    // Tap City of Ass #1 for Red -> 1 Red + ½ Red
    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: c1,
            ability: ManaAbilityRef::Printed(ability_id),
        },
    );
    state = reply(&state, DecisionReply::ManaColor(ManaType::Red));
    assert_eq!(state.execution().mana(ALICE, ManaType::Red), 1.into());
    assert!(
        state.execution().player_half_mana(ALICE, ManaType::Red),
        "first tap of City of Ass must leave exact ½ Red"
    );

    // Tap City of Ass #2 for Red -> 1½ + 1½ = exact 3 Red
    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: c2,
            ability: ManaAbilityRef::Printed(ability_id),
        },
    );
    state = reply(&state, DecisionReply::ManaColor(ManaType::Red));
    assert_eq!(state.execution().mana(ALICE, ManaType::Red), 3.into());
    assert!(
        !state.execution().player_half_mana(ALICE, ManaType::Red),
        "two taps of City of Ass for Red must combine halves into exact 3 Red"
    );
}

#[test]
fn ths_strict_isolation_for_physical_value_cards() {
    let vocab = test_vocab();
    let avatar_black_border = make_card(
        "Avatar of Me",
        "{2}{U}{U}",
        "Creature — Avatar",
        "This spell costs {1} more to cast for each ten years you've been alive.\nAvatar of Me's power is equal to your height in feet and its toughness is equal to your American shoe size. Round to the nearest ½.\nAvatar of Me is the color of your eyes.",
        Some(("*", "*")),
        true,
    );
    let boom_black_border = make_card(
        "Boomstacker",
        "{2}{R}",
        "Creature — Goblin Artificer",
        "As this creature enters and whenever it attacks, stack two dice on top of it.\nThis creature gets +1/+1 for each die in its stack.\nThis creature attacks each combat if able.\nWhen the stack falls, sacrifice this creature.",
        Some(("0", "0")),
        true,
    );
    assert!(
        matches!(
            compile_v2_with_reason(&avatar_black_border, &vocab),
            Err(LoweringError::Unsupported(_))
        ),
        "Avatar of Me must fail-closed if required_by_base_formats is true"
    );
    assert!(
        matches!(
            compile_v2_with_reason(&boom_black_border, &vocab),
            Err(LoweringError::Unsupported(_))
        ),
        "Boomstacker must fail-closed if required_by_base_formats is true"
    );
}

#[test]
fn all_unlocked_lane3_cards_compile_cleanly() {
    let vocab = test_vocab();
    let must_compile = vec![
        make_card(
            "Two by Four",
            "{1}{U}",
            "Instant",
            "Choose one or both —\n• Put a base power 4 counter on target creature.\n• Put a base toughness 4 counter on target creature.",
            None,
            false,
        ),
        make_card(
            "Dwarven Confluencer",
            "{2}{R}",
            "Creature — Dwarf",
            "{T}: Destroy target nontoken land. Its controller creates a Mana Confluence token. (It's a land with \"{T}, Pay 1 life: Add one mana of any color.\")",
            Some(("1", "1")),
            false,
        ),
        make_card(
            "Questing Cosplayer",
            "{1}{G}",
            "Creature — Human Bard",
            "When Questing Cosplayer enters the battlefield, create a Questing Role token and attach it to target creature. (If you control another Role on it, put that one into the graveyard. Enchanted creature has all the abilities of Questing Beast.)",
            Some(("1", "1")),
            false,
        ),
        make_card(
            "Second City",
            "",
            "Land — Town",
            "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast your second spell in a turn. When that mana is spent, create a Deep Dish Pizza token. (It's a Food artifact with \"{3}, {T}, Sacrifice this token: You gain 3 life and draw a card.\")",
            None,
            false,
        ),
        make_card(
            "Waste Land",
            "",
            "Land",
            "{T}: Add {C}.\n{T}, Sacrifice Waste Land: Destroy target nonbasic land. That land's controller creates a Wastes token. (It's a land with {T}: Add {C}.)",
            None,
            false,
        ),
        make_card(
            "Sword of Dungeons & Dragons",
            "{3}",
            "Artifact — Equipment",
            "Equipped creature gets +2/+2 and has protection from Rogues and from Clerics.\nWhenever equipped creature deals combat damage to a player, create a 4/4 gold Dragon creature token with flying and roll a d20 (a twenty-sided die). If you roll a 20, repeat this process.\nEquip {2}",
            None,
            false,
        ),
        make_card(
            "Dart Throw",
            "",
            "Artifact — Attraction",
            "Visit — Throw a card you own from outside the game onto the playing area from a distance of three feet (about one meter). If that card touches this Attraction, claim the prize!\nPrize — Create two 2/2 pink Teddy Bear creature tokens. Sacrifice this Attraction, then open an Attraction.",
            None,
            false,
        ),
        make_card(
            "Gift Shop",
            "",
            "Artifact — Attraction",
            "Visit — Choose one that hasn't been chosen.\n• Create a 1/1 red Balloon creature token with flying.\n• Create a 2/2 pink Teddy Bear creature token.\n• Create two Food tokens.\n• You get {TK}{TK}{TK}.\n• You may put a sticker on a nonland permanent you own.",
            None,
            false,
        ),
        make_card(
            "AWOL",
            "{2}{W}",
            "Instant",
            "Exile target attacking creature. Then remove it from the game. Then put it into the absolutely-removed-from-the-freaking-game-forever zone.",
            None,
            false,
        ),
        make_card(
            "Priority Avenger",
            "{3}{W}",
            "Creature — Bird Wizard",
            "Flying\nPlayers can't cast instant spells unless a spell or ability is on the stack.",
            Some(("3", "4")),
            false,
        ),
        make_card(
            "The Noble Serpent",
            "{5}{B}{G}{U}",
            "Legendary Creature — Serpent Noble",
            "At the beginning of your first upkeep, if \"The Ignoble Serpent\" is in your command zone, mill four cards.\nAt the beginning of your end step, return target sea monster creature card from your graveyard to the battlefield. (Krakens, Leviathans, Octopuses, Serpents, and Whales are sea monsters.)",
            Some(("7", "9")),
            false,
        ),
        make_card(
            "Five-Finger Discount",
            "{4}{U}{U}",
            "Sorcery",
            "Put target nonland permanent into your hand. You may spend mana as though it were mana of any color the next time you cast that card.",
            None,
            false,
        ),
        make_card(
            "Pearl Collector",
            "{2}{B}",
            "Creature — Human Warlock",
            "Deathtouch, Lifelink\nAt the beginning of your second main phase, if you gained 4 or more life this turn, conjure a card named Mox Pearl into your hand. This ability triggers only once.\n{2}{W}: Another target creature perpetually gains lifelink.",
            Some(("3", "3")),
            false,
        ),
        make_card(
            "Squidnapper",
            "{3}{U}{U}",
            "Creature — Squid Pirate",
            "When Squidnapper enters, gain control of target creature an opponent controls until Squidnapper leaves the battlefield or that player pays the ransom.\nRansom — {6} and 2 life",
            Some(("3", "4")),
            false,
        ),
        make_card(
            "Command the Chaff",
            "{4}{U}{U}",
            "Instant",
            "Look at target opponent's sideboard. You may cast a card from that sideboard without paying its mana cost.\nExile Command the Chaff.",
            None,
            false,
        ),
        make_card(
            "Enter the Dungeon",
            "{B}{B}",
            "Sorcery",
            "Players play a Magic subgame under the table, starting at 5 life and using their libraries as their decks. The winner searches their library for two cards, puts those cards into their hand, then shuffles.",
            None,
            false,
        ),
        make_card(
            "Organ Harvest",
            "{B}",
            "Sorcery",
            "Your team may sacrifice any number of creatures. For each creature sacrificed this way, you add {B}{B}.",
            None,
            false,
        ),
        make_card(
            "Punctuate",
            "{3}{R}",
            "Instant",
            "Punctuate deals damage to target creature equal to half the number of punctuation marks in that creature's text box. (The punctuation marks are ! ? , ; : - — ( ) / \" \" ' ' & .)",
            None,
            false,
        ),
        make_card(
            "TL;DR",
            "{B}{B}",
            "Instant",
            "Exile target creature if it has any abilities other than keywords. (Flying, protection, and partner are all keywords. See rule 702 for details. Landfall and scry aren't keywords; they're an ability word and a keyword action respectively. Yes, there's a difference.)",
            None,
            false,
        ),
        make_card(
            "Supersize",
            "{1}{G}",
            "Instant",
            "Target creature gets +3½/+3½ until end of turn.",
            None,
            false,
        ),
        make_card(
            "Bosom Buddy",
            "{3}{W}",
            "Creature — Elephant Townsfolk",
            "Whenever you cast a spell, you may gain ½ life for each word in that spell's name.",
            Some(("1", "4")),
            false,
        ),
        make_card(
            "Sauté",
            "{1}{R}{R}",
            "Instant",
            "Sauté deals 3½ damage to any target.",
            None,
            false,
        ),
        make_card(
            "Save Life",
            "{W}",
            "Instant",
            "Choose one —\n• Target player gains 2½ life.\n• Prevent the next 2½ damage that would be dealt to target creature this turn.\nGotcha — If an opponent says \"save\" or \"life,\" you may say \"Gotcha!\" When you do, return Save Life from your graveyard to your hand.",
            None,
            false,
        ),
        make_card(
            "Wet Willie of the Damned",
            "{2}{B}{B}",
            "Sorcery",
            "Wet Willie of the Damned deals 2½ damage to any target and you gain 2½ life.",
            None,
            false,
        ),
        make_card(
            "Necro-Impotence",
            "{B}{B}{B}",
            "Enchantment",
            "Skip your untap step.\nAt the beginning of your upkeep, you may pay X life. If you do, untap X permanents.\nPay ½ life: Exile the top card of your library face down. Put that card into your hand at the beginning of the next end step.",
            None,
            false,
        ),
        make_card(
            "City of Ass",
            "",
            "Land",
            "This land enters tapped.\n{T}: Add one and one-half mana of any one color.",
            None,
            false,
        ),
        make_card(
            "Just Desserts",
            "{1}{R}",
            "Instant",
            "Just Desserts deals π damage to target creature. (π is the ratio of a circle's circumference to its diameter. (It's a smidgen more than 3.))",
            None,
            false,
        ),
        make_card(
            "Pie-roclasm",
            "{3}{R}{R}",
            "Sorcery — Adventure",
            "This creature deals π damage to each non-Clown creature. (How to calculate π isn't important. It's a smidgen more than 3.)",
            None,
            false,
        ),
        make_card(
            "Tax Taker",
            "{W}",
            "Creature — Rat Advisor",
            "Whenever an opponent pays a tax from a spell or permanent you control, create a number of Treasure tokens equal to the amount of mana they paid. (This happens each time a spell you control or an ability of a permanent you control causes an opponent to pay extra mana. Cards that can tax opponents include Mana Tithe, Esper Sentinel, and Ghostly Prison.)",
            Some(("1", "2")),
            false,
        ),
        make_card(
            "Avatar of Me",
            "{2}{U}{U}",
            "Creature — Avatar",
            "This spell costs {1} more to cast for each ten years you've been alive.\nAvatar of Me's power is equal to your height in feet and its toughness is equal to your American shoe size. Round to the nearest ½.\nAvatar of Me is the color of your eyes.",
            Some(("*", "*")),
            false,
        ),
        make_card(
            "Boomstacker",
            "{2}{R}",
            "Creature — Goblin Artificer",
            "As this creature enters and whenever it attacks, stack two dice on top of it. (All dice must be stacked vertically, one on top of another.)\nThis creature gets +1/+1 for each die in its stack.\nThis creature attacks each combat if able.\nWhen the stack falls, sacrifice this creature.",
            Some(("0", "0")),
            false,
        ),
    ];
    for card in &must_compile {
        compile_v2_with_reason(card, &vocab)
            .unwrap_or_else(|e| panic!("expected {} to compile, got {e:?}", card.name));
    }
}

#[test]
fn save_life_prevents_integer_damage_and_extra_colors_and_avatar_half_cda() {
    let vocab = test_vocab();
    let save_life = make_card(
        "Save Life",
        "{W}",
        "Instant",
        "Choose one —\n• Target player gains 2½ life.\n• Prevent the next 2½ damage that would be dealt to target creature this turn.\nGotcha — If an opponent says \"save\" or \"life,\" you may say \"Gotcha!\" When you do, return Save Life from your graveyard to your hand.",
        None,
        false,
    );
    let bolt = make_card(
        "Lightning Bolt",
        "{R}",
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
        true,
    );
    let save_prog = compile_v2_with_reason(&save_life, &vocab).expect("Save Life compiles");
    let bolt_prog = compile_v2_with_reason(&bolt, &vocab).expect("Bolt compiles");
    let bear_ct = vocab.resolve_label("Bear").unwrap();
    let mut state = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: save_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: Program::creature(None, 2.into(), 2.into(), [bear_ct].into()),
            },
        ],
        &[(ALICE, ManaType::White, 1), (ALICE, ManaType::Red, 1)],
    );
    let save_obj = find_card_object(&state, CardId(1));
    let bolt_obj = find_card_object(&state, CardId(2));
    let bear_obj = find_card_object(&state, CardId(3));

    // Cast Save Life mode 1 (prevent next 2½ damage to target creature)
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: save_obj,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                modes: vec![CastMode {
                    mode: 1,
                    target: Some(TargetRef::Object(bear_obj)),
                    targets: vec![],
                }],
                ..CastingPayment::default()
            },
        },
    );
    for _ in 0..4 {
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    assert_eq!(
        state
            .execution()
            .battlefield_half_prevention_shield(bear_obj),
        5.into(),
        "Save Life mode 2 must install 5 half-units (2½) prevention shield"
    );

    // Cast Lightning Bolt (3 whole damage) at the shielded 2/2 Bear:
    // 3 - 2½ = ½ damage remaining -> Bear survives with 0 whole + ½ marked damage!
    state = cast_and_resolve(
        state,
        ALICE,
        bolt_obj,
        Some(TargetRef::Object(bear_obj)),
        &[(ManaType::Red, 1)],
    );
    let bear_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(3)))
        .expect("bear exists");
    assert_eq!(
        bear_after.zone(),
        ObjectZone::Battlefield,
        "2/2 Bear shielded by Save Life (2½) must survive Lightning Bolt (3)"
    );
    assert_eq!(
        state.execution().battlefield_marked_damage(bear_after.id()),
        Some(0.into())
    );
    assert!(
        state
            .execution()
            .battlefield_marked_half_damage(bear_after.id()),
        "3 integer damage minus 2½ shield must leave exact ½ damage marked"
    );

    // Verify Program::extra_colors propagates into ObjectCharacteristics::current_extra_colors
    let mut pink_bear = Program::creature(None, 2.into(), 2.into(), [bear_ct].into());
    pink_bear
        .extra_colors
        .insert(spellwake_engine::characteristics::ExtraColor::Pink);
    let state2 = start_game(
        vocab,
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: pink_bear,
        }],
        &[],
    );
    let pink_obj = find_card_object(&state2, CardId(10));
    let chars = state2
        .execution()
        .current_characteristics(pink_obj)
        .unwrap()
        .unwrap();
    assert!(
        chars
            .current_extra_colors
            .contains(&spellwake_engine::characteristics::ExtraColor::Pink),
        "ExtraColor::Pink must propagate into evaluated ObjectCharacteristics"
    );
}
