//! Stage 2 Round 2 Lane 4 behavioral and fail-closed tests:
//! - `v2:wave6:choose-word`: `EntryTap::ChooseText` / `EntryChoice::Text` & `PromptDomain::Text`
//! - `v2:cond:wave5`: Tabletop Honor System environmental/physical conditions (`Standing Army`,
//!   `Old-Fashioned Vampire`, `Spirit of the Season`, `Man of Measure`, `Hoisted Hireling`,
//!   `Fat Ass`, `Ghazbán Ogress`, `"Brims" Barone`, `Hat Trick`, `The Superlatorium`)
//! - `v2:cond:wave3-player-choice-condition`: deterministic printing-metadata & turn-history
//!   conditions (`Well Done`, `Very Cryptic Command`, `S.N.E.A.K. Dispatcher`, `Selfie Preservation`,
//!   `Everythingamajig`, `Giant Fan`, `Auspicious Aquarium`, `Burning Cinder Fury`, `Smart Ass`)
//!   and Tabletop Honor System conditions (`A Real Handful`, `Deadhead`, `Astroquarium`, `Sex Appeal`,
//!   `Land Aid '04`, `Phone a Friend`)
//! - `v2:value:fresh-die-roll`: deterministic printing-metadata & game-history value expressions
//!   (`capital offense`, `Punctuate`, `Pygmy Giant`, `Symbol Status`, `Druid of the Sacred Beaker`,
//!   `Knight of the Widget`, `Goblin Girder Gang`, `Infernius Spawnington III, Esq.`, `B-I-N-G-O`,
//!   `Octo Opus`, `Meet and Greet "Sisay"`) and Tabletop Honor System value expressions
//!   (`Granny's Payback`, `Elvish House Party`, `Amped Up`, `Mistakes Were Made`, `Autograph Book`,
//!   `Gimme Five`, `Gus`, `Juggletron`, `Carnival Barker`, `Squirrel Stack`)
//! - Strict fail-closed guardrails:
//!   1. Black-border base-format cards (`required_by_base_formats == true`) MUST NEVER lower
//!      Tabletop Honor System conditions/values (`v2:honor-system:black-border-forbidden`).
//!   2. Fractional quantities (`HalfUnits`, `Pi`) MUST remain fail-closed (no integer truncation).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{CalendarSeason, KeywordAbility},
    combat::CombatRules,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    land::{EntryChoice, EntryTap, EntryTextChoiceKind},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardRarity, PrintingMetadata, Program, ProgramKind},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Alien",
        "Ape",
        "Avatar",
        "Bear",
        "Bird",
        "Brushwagg",
        "Child",
        "Clamfolk",
        "Clown",
        "Crab",
        "Crocodile",
        "Cyborg",
        "Deer",
        "Demon",
        "Dog",
        "Donkey",
        "Druid",
        "Elf",
        "Elemental",
        "Employee",
        "Expansion-Symbol",
        "Fish",
        "Gamer",
        "Giant",
        "Goblin",
        "Grandchild",
        "Guest",
        "Gus",
        "Homarid",
        "Human",
        "Jellyfish",
        "Knight",
        "Kraken",
        "Leviathan",
        "Lobster",
        "Merfolk",
        "Monkey",
        "Nautilus",
        "Octopus",
        "Ogre",
        "Otter",
        "Oyster",
        "Performer",
        "Robot",
        "Rogue",
        "Seal",
        "Serpent",
        "Shaman",
        "Shark",
        "Shrimp",
        "Soldier",
        "Spirit",
        "Sponge",
        "Spy",
        "Squid",
        "Squirrel",
        "Starfish",
        "Treefolk",
        "Trilobite",
        "Turtle",
        "Vampyre",
        "Walrus",
        "Whale",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-r2-lane4-test".into(), [0u8; 32], members)
            .expect("vocab"),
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
        scryfall_id: format!("test-{name}"),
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

fn compile_un_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = make_card(name, type_line, mana_cost, pt, oracle_text, false);
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile Un-card {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate Un-card {name}: {e:?}"));
    program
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
                destination: ObjectDestination::LibraryBottom,
                owner: seat,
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
        "stage2-r2-lane4-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-r2-lane4-v1".into(),
        "stage2-r2-lane4-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(904),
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
    .expect("start game")
    .into_state()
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

fn pay_mana(spec: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: spec
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn find_obj(game: &GameState, card_id: u64) -> &GameObject {
    let id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card_id))
        .unwrap_or_else(|| panic!("missing object for card {card_id}"));
    game.execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("missing object {id:?} for card {card_id}"))
}

fn life(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
}

#[test]
fn honor_system_conditions_and_values_fail_closed_for_base_format_cards() {
    let vocab = test_vocab();
    let honor_cards = [
        (
            "Standing Army",
            "Creature — Human Soldier",
            Some("{2}{W}"),
            Some(("2", "3")),
            "As long as you're standing, this creature has vigilance.",
        ),
        (
            "Fat Ass",
            "Creature — Donkey Shaman",
            Some("{2}{G}"),
            Some(("2", "2")),
            "This creature gets +2/+2 and has trample as long as you're eating.",
        ),
        (
            "Old-Fashioned Vampire",
            "Creature — Vampyre",
            Some("{3}{B}"),
            Some(("3", "3")),
            "Flying\nThis creature gets +2/+2 and has deathtouch as long as it's dark outdoors.",
        ),
        (
            "Hoisted Hireling",
            "Creature — Zombie",
            Some("{2}{B}"),
            Some(("2", "2")),
            "This creature has flying as long as it's being held above the battlefield.",
        ),
        (
            "Man of Measure",
            "Creature — Human Knight",
            Some("{1}{W}"),
            Some(("2", "2")),
            "As long as you're shorter than an opponent, Man of Measure gets +0/+1 and has first strike.\nAs long as you're taller than an opponent, Man of Measure gets +1/+0.",
        ),
        (
            "A Real Handful",
            "Creature — Alien Child Guest",
            Some("{2}{W}"),
            Some(("2", "2")),
            "As long as one or more hands are touching this creature, it gets +2/+2.\nAs long as two or more hands are touching this creature, it has menace.\nAs long as three or more hands are touching this creature, it has lifelink.",
        ),
        (
            "Deadhead",
            "Creature — Zombie",
            Some("{2}{B}"),
            Some(("3", "3")),
            "{0}: Return this card from your graveyard to the battlefield. Activate only if an opponent isn't touching their hand (of cards).",
        ),
        (
            "Granny's Payback",
            "Sorcery",
            Some("{7}{G}"),
            None,
            "You gain life equal to your age.",
        ),
        (
            "Elvish House Party",
            "Creature — Elf Rogue",
            Some("{4}{G}{G}"),
            Some(("*", "*")),
            "Elvish House Party's power and toughness are each equal to the current hour, using the twelve-hour system.",
        ),
        (
            "Amped Up",
            "Sorcery",
            Some("{4}{R}"),
            None,
            "This spell costs {1} less to cast for each electrical socket in a wall or floor you can see from your seat.\nGain control of target creature until end of turn. Untap that creature. Until end of turn, it gets +3/+0 and gains haste.",
        ),
    ];

    for (name, ty, mc, pt, text) in honor_cards {
        // 1. MUST FAIL CLOSED for base-format black-border cards!
        let base_card = make_card(name, ty, mc, pt, text, true);
        let base_err = compile_v2_with_reason(&base_card, &vocab).expect_err(&format!(
            "{name} MUST fail closed when required_by_base_formats=true"
        ));
        assert_eq!(
            base_err,
            LoweringError::Unsupported("v2:honor-system:black-border-forbidden"),
            "{name} must fail with v2:honor-system:black-border-forbidden"
        );

        // 2. MUST SUCCEED & VALIDATE for non-base-format Un-set cards!
        let un_prog = compile_un_card(&vocab, name, ty, mc, pt, text);
        assert!(
            un_prog.validate(&vocab).is_ok(),
            "{name} failed validation as Un-card"
        );
    }
}

#[test]
fn fractional_half_units_and_pi_remain_fail_closed() {
    let vocab = test_vocab();

    // Exact fractional ½-unit and π primitives now compile cleanly without integer truncation.
    let saute = make_card(
        "Sauté",
        "Instant",
        Some("{3}{R}"),
        None,
        "Sauté deals 3½ damage to any target.",
        false,
    );
    let saute_prog = compile_v2_with_reason(&saute, &vocab).expect("Sauté must compile");
    saute_prog.validate(&vocab).expect("Sauté validates");
    let ProgramKind::Spell(saute_spell) = &saute_prog.kind else {
        panic!("Sauté must compile as a spell");
    };
    assert!(
        saute_spell.body.instructions.iter().any(|i| matches!(
            i,
            spellwake_engine::program::Instruction::DealDamage(spec)
                if spec.amount
                    == spellwake_engine::program::DamageAmountSpec::HalfUnits(
                        spellwake_engine::program::ValueExpr::literal(7)
                    )
        )),
        "Sauté must emit exact DamageAmountSpec::HalfUnits(7)"
    );

    let wet_willie = make_card(
        "Wet Willie of the Damned",
        "Sorcery",
        Some("{2}{B}"),
        None,
        "Wet Willie of the Damned deals 2½ damage to any target and you gain 2½ life.",
        false,
    );
    let ww_prog =
        compile_v2_with_reason(&wet_willie, &vocab).expect("Wet Willie of the Damned must compile");
    ww_prog
        .validate(&vocab)
        .expect("Wet Willie of the Damned validates");
    let ProgramKind::Spell(ww_spell) = &ww_prog.kind else {
        panic!("Wet Willie of the Damned must compile as a spell");
    };
    assert!(
        ww_spell.body.instructions.iter().any(|i| matches!(
            i,
            spellwake_engine::program::Instruction::DealDamage(spec)
                if spec.amount
                    == spellwake_engine::program::DamageAmountSpec::HalfUnits(
                        spellwake_engine::program::ValueExpr::literal(5)
                    )
        )),
        "Wet Willie must emit exact DamageAmountSpec::HalfUnits(5)"
    );
    assert!(
        ww_spell.body.instructions.iter().any(|i| matches!(
            i,
            spellwake_engine::program::Instruction::AdjustLife(spec)
                if spec.op
                    == spellwake_engine::toolbox::LifeOp::GainHalfUnits(
                        spellwake_engine::program::ValueExpr::literal(5)
                    )
        )),
        "Wet Willie must emit exact LifeOp::GainHalfUnits(5)"
    );

    let just_desserts = make_card(
        "Just Desserts",
        "Instant",
        Some("{1}{R}"),
        None,
        "Just Desserts deals π damage to target creature.",
        false,
    );
    let jd_prog =
        compile_v2_with_reason(&just_desserts, &vocab).expect("Just Desserts must compile");
    jd_prog.validate(&vocab).expect("Just Desserts validates");
    let ProgramKind::Spell(jd_spell) = &jd_prog.kind else {
        panic!("Just Desserts must compile as a spell");
    };
    assert!(
        jd_spell.body.instructions.iter().any(|i| matches!(
            i,
            spellwake_engine::program::Instruction::DealDamage(spec)
                if spec.amount
                    == spellwake_engine::program::DamageAmountSpec::PiUnits(
                        spellwake_engine::program::ValueExpr::literal(1)
                    )
        )),
        "Just Desserts must emit exact DamageAmountSpec::PiUnits"
    );

    let city_of_ass = make_card(
        "City of Ass",
        "Land",
        None,
        None,
        "This land enters tapped.\n{T}: Add one and one-half mana of any one color.",
        false,
    );
    let coa_prog = compile_v2_with_reason(&city_of_ass, &vocab).expect("City of Ass must compile");
    coa_prog.validate(&vocab).expect("City of Ass validates");
    assert!(
        coa_prog.mana.iter().any(|ab| {
            matches!(
                &ab.output,
                spellwake_engine::mana::ManaOutput::ChooseColorHalf { half_amount, .. }
                    if *half_amount == RulesInteger::from(3)
            )
        }),
        "City of Ass must emit exact ManaOutput::ChooseColorHalf(3)"
    );

    // Fractional quantities in non-fractional integer consumers must still fail closed.
    let invalid_fractional = make_card(
        "Fractional Draw",
        "Sorcery",
        Some("{U}"),
        None,
        "Draw ½ cards.",
        false,
    );
    assert!(
        compile_v2_with_reason(&invalid_fractional, &vocab).is_err(),
        "fractional quantities in non-fractional consumers must remain fail-closed"
    );
}

#[test]
fn choose_word_entry_choice_records_and_validates_text() {
    let vocab = test_vocab();
    let censorship = compile_un_card(
        &vocab,
        "Censorship",
        "Enchantment",
        Some("{W}"),
        None,
        "As this enchantment enters, choose a word.\nWhenever a player says the chosen word, this enchantment deals 2 damage to that player.",
    );
    let entry_tap = match &censorship.kind {
        ProgramKind::Permanent(p) => p.entry_tap,
        _ => None,
    };
    assert_eq!(
        entry_tap,
        Some(EntryTap::ChooseText(EntryTextChoiceKind::Word))
    );

    let game = start_game(
        vocab,
        vec![SeedCard {
            card: CardId(1),
            destination: ObjectDestination::Hand,
            owner: ALICE,
            program: censorship,
        }],
        &[(ALICE, ManaType::White, 2)],
    );

    let spell_id = find_obj(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    // Both players pass -> resolution pauses for EntryChoice::Text.
    let game = pass(&pass(&game));
    let pending = game
        .pending_decision()
        .expect("Censorship entry must pause for word choice");

    // Blank text must be rejected.
    let blank_res = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: pending.chooser(),
        command: GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::EntryChoice(EntryChoice::Text("   ".to_owned())),
        },
    });
    assert!(blank_res.is_err(), "blank chosen word must be rejected");

    // Valid word succeeds and persists on the entering permanent.
    let game = reply(
        &game,
        DecisionReply::EntryChoice(EntryChoice::Text("counter".to_owned())),
    );

    let perm = find_obj(&game, 1);
    assert_eq!(perm.zone(), ObjectZone::Battlefield);
    assert_eq!(game.entry_chosen_text(perm.id()), Some("counter"));
}

#[test]
fn tabletop_honor_system_static_conditions_evaluate_live() {
    let vocab = test_vocab();
    let standing_army = compile_un_card(
        &vocab,
        "Standing Army",
        "Creature — Human Soldier",
        Some("{2}{W}"),
        Some(("2", "3")),
        "As long as you're standing, this creature has vigilance.",
    );
    let vampire = compile_un_card(
        &vocab,
        "Old-Fashioned Vampire",
        "Creature — Vampyre",
        Some("{3}{B}"),
        Some(("3", "3")),
        "Flying\nThis creature gets +2/+2 and has deathtouch as long as it's dark outdoors.",
    );
    let handful = compile_un_card(
        &vocab,
        "A Real Handful",
        "Creature — Alien Child Guest",
        Some("{2}{W}"),
        Some(("2", "2")),
        "As long as one or more hands are touching this creature, it gets +2/+2.\nAs long as two or more hands are touching this creature, it has menace.\nAs long as three or more hands are touching this creature, it has lifelink.",
    );
    let measure = compile_un_card(
        &vocab,
        "Man of Measure",
        "Creature — Human Knight",
        Some("{1}{W}"),
        Some(("2", "2")),
        "As long as you're shorter than an opponent, Man of Measure gets +0/+1 and has first strike.\nAs long as you're taller than an opponent, Man of Measure gets +1/+0.",
    );

    let mut game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: standing_army,
            },
            SeedCard {
                card: CardId(2),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: vampire,
            },
            SeedCard {
                card: CardId(3),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: handful,
            },
            SeedCard {
                card: CardId(4),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: measure,
            },
        ],
        &[],
    );

    let army_id = find_obj(&game, 1).id();
    let vamp_id = find_obj(&game, 2).id();
    let hand_id = find_obj(&game, 3).id();
    let meas_id = find_obj(&game, 4).id();

    // Baseline: none of the tabletop flags are set.
    let eval = game.execution().evaluated_characteristics().expect("eval");
    assert!(!eval.objects[&army_id].has_keyword(KeywordAbility::Vigilance));
    assert_eq!(
        eval.objects[&vamp_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        3.into()
    );
    assert!(!eval.objects[&vamp_id].has_keyword(KeywordAbility::Deathtouch));
    assert_eq!(
        eval.objects[&hand_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into()
    );
    assert!(!eval.objects[&hand_id].has_keyword(KeywordAbility::Menace));
    assert!(!eval.objects[&hand_id].has_keyword(KeywordAbility::Lifelink));
    assert_eq!(
        eval.objects[&meas_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into()
    );
    assert_eq!(
        eval.objects[&meas_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        2.into()
    );

    // Toggle tabletop states on!
    game.tabletop_state_mut().standing_seats.insert(ALICE);
    game.tabletop_state_mut().dark_outdoors = true;
    game.tabletop_state_mut()
        .hands_touching_object
        .insert(hand_id, 2);
    game.tabletop_state_mut()
        .player_height_mm
        .insert(ALICE, 1700);
    game.tabletop_state_mut().player_height_mm.insert(BOB, 1850);

    let eval = game.execution().evaluated_characteristics().expect("eval2");
    assert!(eval.objects[&army_id].has_keyword(KeywordAbility::Vigilance));
    assert_eq!(
        eval.objects[&vamp_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        5.into()
    );
    assert!(eval.objects[&vamp_id].has_keyword(KeywordAbility::Deathtouch));
    assert_eq!(
        eval.objects[&hand_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        4.into()
    );
    assert!(eval.objects[&hand_id].has_keyword(KeywordAbility::Menace));
    assert!(!eval.objects[&hand_id].has_keyword(KeywordAbility::Lifelink));
    assert_eq!(
        eval.objects[&meas_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into()
    );
    assert_eq!(
        eval.objects[&meas_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        3.into()
    );
    assert!(eval.objects[&meas_id].has_keyword(KeywordAbility::FirstStrike));

    // Raise hands to 3 and make Alice taller than Bob.
    game.tabletop_state_mut()
        .hands_touching_object
        .insert(hand_id, 3);
    game.tabletop_state_mut()
        .player_height_mm
        .insert(ALICE, 1950);
    let eval = game.execution().evaluated_characteristics().expect("eval3");
    assert!(eval.objects[&hand_id].has_keyword(KeywordAbility::Lifelink));
    assert_eq!(
        eval.objects[&meas_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        3.into()
    );
    assert_eq!(
        eval.objects[&meas_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        2.into()
    );
    assert!(!eval.objects[&meas_id].has_keyword(KeywordAbility::FirstStrike));
}

#[test]
fn well_done_and_capital_offense_use_real_printing_metadata() {
    let vocab = test_vocab();
    let well_done = compile_un_card(
        &vocab,
        "Well Done",
        "Sorcery",
        Some("{2}{R}"),
        None,
        "Well Done deals 5 damage to target creature. If that creature is rare or mythic rare, Well Done deals 3 damage to that creature's controller.",
    );
    let capital_offense = compile_un_card(
        &vocab,
        "capital offense",
        "Instant",
        Some("{2}{B}{B}"),
        None,
        "target creature gets -x/-x until end of turn, where x is the number of times a capital letter appears in its rules text. (ignore reminder text and flavor text.)",
    );

    let mut rare_bear = Program::creature(
        None,
        RulesInteger::from(6),
        RulesInteger::from(6),
        BTreeSet::from([vocab.resolve_label("Bear").unwrap()]),
    );
    rare_bear.printing_metadata = Some(Box::new(PrintingMetadata {
        rarity: Some(CardRarity::Rare),
        // 3 capital letters outside parentheses ('F', 'W', 'T'); 'I' inside reminder text ignored.
        rules_text: Some("Flying (Ignore this.)\nWhen This enters, draw a card.".to_owned()),
        ..PrintingMetadata::default()
    }));

    let mut common_bear = Program::creature(
        None,
        RulesInteger::from(6),
        RulesInteger::from(6),
        BTreeSet::from([vocab.resolve_label("Bear").unwrap()]),
    );
    common_bear.printing_metadata = Some(Box::new(PrintingMetadata {
        rarity: Some(CardRarity::Common),
        ..PrintingMetadata::default()
    }));

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                destination: ObjectDestination::Hand,
                owner: ALICE,
                program: well_done.clone(),
            },
            SeedCard {
                card: CardId(2),
                destination: ObjectDestination::Hand,
                owner: ALICE,
                program: well_done,
            },
            SeedCard {
                card: CardId(3),
                destination: ObjectDestination::Hand,
                owner: ALICE,
                program: capital_offense,
            },
            SeedCard {
                card: CardId(10),
                destination: ObjectDestination::Battlefield { controller: BOB },
                owner: BOB,
                program: rare_bear,
            },
            SeedCard {
                card: CardId(11),
                destination: ObjectDestination::Battlefield { controller: BOB },
                owner: BOB,
                program: common_bear,
            },
        ],
        &[(ALICE, ManaType::Red, 6), (ALICE, ManaType::Black, 4)],
    );

    // 1. Cast Well Done targeting Common Bear -> Bob takes 0 damage.
    let wd1 = find_obj(&game, 1).id();
    let common_id = find_obj(&game, 11).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: wd1,
            target: Some(TargetRef::Object(common_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    let game = pass(&pass(&game));
    assert_eq!(life(&game, BOB), RulesInteger::from(20));

    // 2. Cast Well Done targeting Rare Bear -> Bob takes 3 damage!
    let wd2 = find_obj(&game, 2).id();
    let rare_id = find_obj(&game, 10).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: wd2,
            target: Some(TargetRef::Object(rare_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    let game = pass(&pass(&game));
    assert_eq!(life(&game, BOB), RulesInteger::from(17));

    // 3. Cast capital offense targeting Rare Bear (6/6 with 5 damage marked, 3 capitals -> 3/3 -> dies!).
    let cap = find_obj(&game, 3).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: cap,
            target: Some(TargetRef::Object(rare_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 4)]),
                ..CastingPayment::default()
            },
        },
    );
    let game = pass(&pass(&game));
    assert_eq!(
        find_obj(&game, 10).zone(),
        ObjectZone::Graveyard(BOB),
        "Rare Bear (6/6 - 3/3 = 3/3 with 5 damage marked) must die to state-based actions"
    );
}

#[test]
fn spirit_of_the_season_and_grannys_payback_execute_faithfully() {
    let vocab = test_vocab();
    let spirit = compile_un_card(
        &vocab,
        "Spirit of the Season",
        "Creature — Treefolk Spirit",
        Some("{2}{G}"),
        Some(("3", "3")),
        "When this creature enters, it gains haste if it's summer. Put a +1/+1 counter on it if it's autumn. You gain 5 life if it's winter. If it's spring, search your library for a basic land card, reveal it, put it into your hand, then shuffle.",
    );
    let payback = compile_un_card(
        &vocab,
        "Granny's Payback",
        "Sorcery",
        Some("{7}{G}"),
        None,
        "You gain life equal to your age.",
    );

    let mut game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                destination: ObjectDestination::Hand,
                owner: ALICE,
                program: spirit,
            },
            SeedCard {
                card: CardId(2),
                destination: ObjectDestination::Hand,
                owner: ALICE,
                program: payback,
            },
        ],
        &[(ALICE, ManaType::Green, 12)],
    );

    game.tabletop_state_mut().current_season = Some(CalendarSeason::Winter);
    game.tabletop_state_mut().player_age_years.insert(ALICE, 42);

    // Cast Spirit of the Season in Winter -> gains 5 life (20 -> 25).
    let spirit_id = find_obj(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spirit_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve creature + ETB trigger.
    let game = pass(&pass(&pass(&pass(&game))));
    assert_eq!(life(&game, ALICE), RulesInteger::from(25));

    // Cast Granny's Payback -> gains 42 life (25 -> 67).
    let payback_id = find_obj(&game, 2).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: payback_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 8)]),
                ..CastingPayment::default()
            },
        },
    );
    let game = pass(&pass(&game));
    assert_eq!(life(&game, ALICE), RulesInteger::from(67));
}

#[test]
fn symbol_status_and_printing_metadata_helpers_compute_exact_counts() {
    let vocab = test_vocab();
    let symbol_status = compile_un_card(
        &vocab,
        "Symbol Status",
        "Sorcery",
        Some("{2}{G}{G}"),
        None,
        "Create a 1/1 colorless Expansion-Symbol creature token for each different expansion symbol among permanents you control.",
    );

    let bear = vocab.resolve_label("Bear").unwrap();
    let make_bear_with_set = |set: &str| {
        let mut p = Program::creature(
            None,
            RulesInteger::from(2),
            RulesInteger::from(2),
            BTreeSet::from([bear]),
        );
        p.printing_metadata = Some(Box::new(PrintingMetadata {
            set_code: Some(set.to_owned()),
            ..PrintingMetadata::default()
        }));
        p
    };

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                destination: ObjectDestination::Hand,
                owner: ALICE,
                program: symbol_status,
            },
            SeedCard {
                card: CardId(10),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: make_bear_with_set("lea"),
            },
            SeedCard {
                card: CardId(11),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: make_bear_with_set("LEA"),
            },
            SeedCard {
                card: CardId(12),
                destination: ObjectDestination::Battlefield { controller: ALICE },
                owner: ALICE,
                program: make_bear_with_set("unh"),
            },
        ],
        &[(ALICE, ManaType::Green, 4)],
    );

    let spell_id = find_obj(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 4)]),
                ..CastingPayment::default()
            },
        },
    );
    let game = pass(&pass(&game));
    let game = reply(
        &game,
        DecisionReply::TimestampOrder(vec![
            spellwake_engine::token::TokenBatchMember::new(0),
            spellwake_engine::token::TokenBatchMember::new(1),
        ]),
    );

    // 2 distinct expansion symbols ("lea" and "unh") -> 2 Expansion-Symbol tokens created!
    let token_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .count();
    assert_eq!(token_count, 2);

    // Direct unit check on PrintingMetadata helpers (punctuation, numbers, counters, art tags).
    let meta = PrintingMetadata {
        rules_text: Some(
            "Tap: Deal 7 damage! (Really, 12?)\nPut a +1/+1 counter on it.".to_owned(),
        ),
        flavor_text: Some("\"Hello, world!\"".to_owned()),
        art_tags: BTreeSet::from(["Tree".to_owned(), "Hat".to_owned()]),
        ..PrintingMetadata::default()
    };
    assert_eq!(meta.lines_of_rules_text(), 2);
    assert_eq!(meta.lines_of_flavor_text(), 1);
    assert_eq!(meta.capital_letters_in_rules_text(), 3); // T, D, P (R in parens ignored)
    assert_eq!(meta.max_number_in_text_box(), 12);
    assert!(meta.refers_to_any_counter());
    assert!(meta.has_art_tag("tree"));
    assert!(meta.has_art_tag("HAT"));
    assert!(!meta.has_art_tag("chair"));
}
