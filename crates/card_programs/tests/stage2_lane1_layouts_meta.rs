//! Behavioral and fail-closed tests for Stage 2 Lane 1:
//! 1. `reversible_card` Omen layout lowering + CR 720.3d shuffle-into-library execution.
//! 2. `double_faced_token` layout lowering (`HelperCard` identical, blank `"Token"` art-back,
//!    dual-sided `auxiliary_back` non-transforming cardboard, and fail-closed rejection).
//! 3. Unstable `host` and `augment` layout lowering (`Supertype::Host`, `AugmentDef`,
//!    `AugmentHeader::Trigger` / `AugmentHeader::Activated`, `instant_speed`).
//! 4. `SpellSubtype::Vengeance` graveyard-only cast and exile-on-resolution without adventure cast.
//! 5. Closed, card-type-scoped `SupplementalSubtype` and historical/Acorn card-type parsing.
//! 6. Exact fractional (`HalfInteger`) and special (`StarSquared`, `Infinity`, `QuestionMark`)
//!    `PrintedStat` parsing and fail-closed rejection of invalid P/T strings.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::PrintedStat,
    combat::CombatRules,
    effects::SeedCard,
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{AugmentHeader, CardType, Program, SpellSubtype, Supertype, SupplementalSubtype},
    setup::GameSeed,
    stack_window::WindowPhase,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Angel",
        "Bird",
        "Cat",
        "Construct",
        "Dinosaur",
        "Dragon",
        "Elephant",
        "Goblin",
        "God",
        "Licid",
        "Ninja",
        "Rat",
        "Sorcerer",
        "Specter",
        "Turtle",
        "Vampire",
        "Villain",
        "Wolf",
        "Zombie",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-lane1-test".into(), [0u8; 32], members)
            .expect("valid test vocab"),
    )
}

fn face(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> CatalogFace {
    CatalogFace {
        name: name.to_owned(),
        type_line: Some(type_line.to_owned()),
        oracle_text: Some(oracle_text.to_owned()),
        mana_cost: mana_cost.map(str::to_owned),
        power: pt.map(|(p, _)| p.to_owned()),
        toughness: pt.map(|(_, t)| t.to_owned()),
        color_indicator: None,
    }
}

fn make_card(layout: &str, name: &str, faces: Vec<CatalogFace>) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: layout.to_owned(),
        faces,
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "test",
    }
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let seats = vec![ALICE, BOB];
    for (seat_idx, &seat) in seats.iter().enumerate() {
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
        "stage2-lane1-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-lane1-v1".into(),
        "stage2-lane1-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            seats,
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
fn reversible_card_omen_compiles_and_shuffles_into_library_on_resolution() {
    let vocab = test_vocab();
    let dragon = face(
        "Marang River Regent",
        "Creature \u{2014} Dragon",
        Some("{4}{U}{U}"),
        Some(("6", "7")),
        "Flying",
    );
    let omen = face(
        "Coil and Catch",
        "Instant \u{2014} Omen",
        Some("{3}{U}"),
        None,
        "Draw a card.",
    );
    let card = make_card(
        "reversible_card",
        "Marang River Regent // Coil and Catch // Marang River Regent",
        vec![dragon, omen],
    );
    let program =
        compile_v2_with_reason(&card, &vocab).expect("reversible_card Omen must compile cleanly");
    let omen_face = program.adventure.as_ref().expect("Omen spell face");
    assert!(omen_face.spell_subtypes.contains(&SpellSubtype::Omen));
    assert!(!omen_face.spell_subtypes.contains(&SpellSubtype::Adventure));

    // Behavioral check: cast the Omen face and verify CR 720.3d shuffle into owner's library.
    let g = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program,
        }],
        &[(ALICE, ManaType::Blue, 4)],
    )
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![0; 32]));
    let omen_obj = object(&g, 1).id();
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: omen_obj,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                adventure: true,
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let g = pass(&g);
    let g = pass(&g);

    assert_eq!(
        object(&g, 1).zone(),
        ObjectZone::Library(ALICE),
        "Resolved Omen from reversible_card must shuffle into owner's library, not Exile/Graveyard"
    );
}

#[test]
fn double_faced_token_variants_and_fail_closed() {
    let vocab = test_vocab();

    // 1. Identical helper card (`Punchcard // Punchcard`).
    let punchcard = make_card(
        "double_faced_token",
        "Punchcard // Punchcard",
        vec![
            face("Punchcard", "Card", None, None, ""),
            face("Punchcard", "Card", None, None, ""),
        ],
    );
    let p_prog = compile_v2_with_reason(&punchcard, &vocab).expect("Punchcard compiles");
    assert!(p_prog.card_types.contains(&CardType::HelperCard));
    assert!(p_prog.auxiliary_back.is_none());
    assert!(p_prog.reverse_face().is_none());

    // 2. Unstable full-art token with blank `"Token"` art-back (`Angel // Angel`).
    let angel = make_card(
        "double_faced_token",
        "Angel // Angel",
        vec![
            face(
                "Angel",
                "Token Creature \u{2014} Angel",
                None,
                Some(("4", "4")),
                "Flying",
            ),
            face("Angel", "Token", None, None, ""),
        ],
    );
    let a_prog = compile_v2_with_reason(&angel, &vocab).expect("Unstable art-back token compiles");
    assert!(a_prog.card_types.contains(&CardType::Creature));
    assert!(a_prog.auxiliary_back.is_none());
    assert!(a_prog.reverse_face().is_none());

    // 3. Dual-sided independent token cardboard (`Vampire // Treasure`).
    let dual = make_card(
        "double_faced_token",
        "Vampire // Treasure",
        vec![
            face(
                "Vampire",
                "Token Creature \u{2014} Vampire",
                None,
                Some(("1", "1")),
                "Lifelink",
            ),
            face(
                "Treasure",
                "Token Artifact \u{2014} Treasure",
                None,
                None,
                "{T}, Sacrifice this artifact: Add one mana of any color.",
            ),
        ],
    );
    let d_prog = compile_v2_with_reason(&dual, &vocab).expect("Vampire // Treasure compiles");
    assert!(d_prog.card_types.contains(&CardType::Creature));
    assert!(
        d_prog.reverse_face().is_none(),
        "Non-transforming dual-sided token must never expose transform_back"
    );
    let aux = d_prog
        .auxiliary_back
        .as_ref()
        .expect("auxiliary_back must carry Treasure face");
    assert!(aux.card_types.contains(&CardType::Artifact));
    assert!(!aux.mana.is_empty());

    // 4. Fail-closed: non-token / non-auxiliary `Creature // Creature` with `double_faced_token`.
    let bogus = make_card(
        "double_faced_token",
        "Wolf // Rat",
        vec![
            face(
                "Wolf",
                "Creature \u{2014} Wolf",
                Some("{1}{G}"),
                Some(("2", "2")),
                "",
            ),
            face(
                "Rat",
                "Creature \u{2014} Rat",
                Some("{B}"),
                Some(("1", "1")),
                "",
            ),
        ],
    );
    assert!(
        compile_v2_with_reason(&bogus, &vocab).is_err(),
        "Non-token double_faced_token must fail closed"
    );
}

#[test]
fn host_and_augment_layouts_compile_faithfully_and_fail_closed() {
    let vocab = test_vocab();

    // 1. Host creature (`Dirty Rat`).
    let host = make_card(
        "host",
        "Dirty Rat",
        vec![face(
            "Dirty Rat",
            "Host Creature \u{2014} Rat",
            Some("{1}{B}"),
            Some(("1", "1")),
            "When this creature enters, target opponent discards a card.",
        )],
    );
    let host_prog = compile_v2_with_reason(&host, &vocab).expect("Host creature compiles");
    assert!(host_prog.supertypes.contains(&Supertype::Host));
    assert!(host_prog.card_types.contains(&CardType::Creature));
    assert_eq!(host_prog.triggered.len(), 1);

    // 2. Augment with trigger header (`Humming-`).
    let humming = make_card(
        "augment",
        "Humming-",
        vec![face(
            "Humming-",
            "Creature \u{2014} Bird",
            Some(""),
            Some(("+2", "+3")),
            "Flying\nWhenever you attack with two or more creatures,\nAugment {3}{W}",
        )],
    );
    let hum_prog = compile_v2_with_reason(&humming, &vocab).expect("Humming- compiles");
    let aug = hum_prog.augment.as_ref().expect("AugmentDef present");
    assert_eq!(aug.power_delta, 2.into());
    assert_eq!(aug.toughness_delta, 3.into());
    assert!(!aug.instant_speed);
    assert!(matches!(aug.header, AugmentHeader::Trigger { .. }));

    // 3. Augment with activated header (`Steam-Powered`).
    let steam = make_card(
        "augment",
        "Steam-Powered",
        vec![face(
            "Steam-Powered",
            "Artifact Creature \u{2014} Construct",
            Some(""),
            Some(("+0", "+4")),
            "{5}:\nAugment {4}",
        )],
    );
    let steam_prog = compile_v2_with_reason(&steam, &vocab).expect("Steam-Powered compiles");
    let steam_aug = steam_prog.augment.as_ref().expect("AugmentDef present");
    assert_eq!(steam_aug.power_delta, 0.into());
    assert_eq!(steam_aug.toughness_delta, 4.into());
    assert!(matches!(steam_aug.header, AugmentHeader::Activated { .. }));

    // 4. Augment with instant-speed static (`Ninja`).
    let ninja = make_card(
        "augment",
        "Ninja",
        vec![face(
            "Ninja",
            "Creature \u{2014} Ninja",
            Some(""),
            Some(("+1", "+0")),
            "You may activate this card's augment ability any time you could cast an instant.\nWhenever this creature deals combat damage to a player,\nAugment {2}{B}",
        )],
    );
    let ninja_prog = compile_v2_with_reason(&ninja, &vocab).expect("Ninja compiles");
    let ninja_aug = ninja_prog.augment.as_ref().expect("AugmentDef present");
    assert!(ninja_aug.instant_speed);

    // 5. Fail-closed: `Host` supertype on a non-creature fails closed.
    let bad_host = make_card(
        "host",
        "Bad Host",
        vec![face("Bad Host", "Host Artifact", Some("{2}"), None, "")],
    );
    assert!(
        compile_v2_with_reason(&bad_host, &vocab).is_err(),
        "Host supertype on non-creature must fail closed"
    );

    // 6. Fail-closed: `augment` layout without Augment header fails closed.
    let bad_aug = make_card(
        "augment",
        "Broken-",
        vec![face(
            "Broken-",
            "Creature \u{2014} Bird",
            Some(""),
            Some(("+1", "+1")),
            "Augment {2}{W}",
        )],
    );
    assert!(
        compile_v2_with_reason(&bad_aug, &vocab).is_err(),
        "augment layout missing header must fail closed"
    );
}

#[test]
fn vengeance_spell_casts_only_from_graveyard_and_exiles_without_adventure_permission() {
    let vocab = test_vocab();
    let hela = make_card(
        "adventure",
        "Hela, Mistress of Darkness // Dark Tutor",
        vec![
            face(
                "Hela, Mistress of Darkness",
                "Legendary Creature \u{2014} God Sorcerer Villain",
                Some("{4}{B}{B}"),
                Some(("6", "6")),
                "",
            ),
            face(
                "Dark Tutor",
                "Sorcery \u{2014} Vengeance",
                Some("{1}{B}{B}"),
                None,
                "You lose 3 life.",
            ),
        ],
    );
    let hela_prog = compile_v2_with_reason(&hela, &vocab).expect("Hela // Dark Tutor compiles");
    let veng = hela_prog
        .adventure
        .as_ref()
        .expect("Vengeance face present");
    assert!(veng.spell_subtypes.contains(&SpellSubtype::Vengeance));
    assert!(!veng.spell_subtypes.contains(&SpellSubtype::Adventure));
    assert!(!veng.spell_subtypes.contains(&SpellSubtype::Omen));

    // 1. Fail-closed: casting Dark Tutor (Vengeance) from hand MUST be rejected.
    let g_hand = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: hela_prog.clone(),
        }],
        &[(ALICE, ManaType::Black, 3)],
    );
    let obj_hand = object(&g_hand, 1).id();
    assert!(
        g_hand
            .advance(GameInput {
                basis: g_hand.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: obj_hand,
                    target: None,
                    payment: CastingPayment {
                        mana: pay_mana(&[(ManaType::Black, 3)]),
                        adventure: true,
                        ..CastingPayment::default()
                    },
                },
            })
            .is_err(),
        "Vengeance spell must NOT be castable from hand"
    );

    // 2. Positive: casting Dark Tutor from owner's graveyard succeeds and exiles on resolution.
    let g_gy = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: hela_prog,
        }],
        &[(ALICE, ManaType::Black, 9)],
    );
    let obj_gy = object(&g_gy, 1).id();
    let g_gy = advance(
        &g_gy,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj_gy,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                adventure: true,
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let g_gy = pass(&g_gy);
    let g_gy = pass(&g_gy);

    let after = object(&g_gy, 1);
    assert_eq!(
        after.zone(),
        ObjectZone::Exile,
        "Resolved Vengeance spell must go to Exile"
    );

    // 3. Fail-closed: Hela must NOT be castable from Exile (Vengeance does not grant Adventure).
    assert!(
        g_gy.advance(GameInput {
            basis: g_gy.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: after.id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 6)]),
                    ..CastingPayment::default()
                },
            },
        })
        .is_err(),
        "Vengeance exile must NOT grant Adventure cast-from-exile permission"
    );
}

#[test]
fn supplemental_subtypes_and_historical_card_types_are_strictly_scoped() {
    let vocab = test_vocab();

    // Historical `Summon <Subtype>` without em-dash.
    let wolf = make_card(
        "normal",
        "Throat Wolf",
        vec![face(
            "Throat Wolf",
            "Summon Wolf",
            Some("{1}{R}{R}"),
            Some(("3", "1")),
            "",
        )],
    );
    let wolf_prog = compile_v2_with_reason(&wolf, &vocab).expect("Summon Wolf compiles");
    assert!(wolf_prog.card_types.contains(&CardType::Creature));
    assert_eq!(wolf_prog.creature_subtypes.len(), 1);

    // Lowercase `instant`.
    let lower_inst = make_card(
        "normal",
        "capital offense",
        vec![face(
            "capital offense",
            "instant",
            Some("{B}"),
            None,
            "Draw a card.",
        )],
    );
    let lower_prog = compile_v2_with_reason(&lower_inst, &vocab).expect("lowercase instant");
    assert!(lower_prog.card_types.contains(&CardType::Instant));

    // `Poly Artifact`.
    let poly = make_card(
        "normal",
        "Orb of Origin",
        vec![face(
            "Orb of Origin",
            "Poly Artifact",
            Some("{0}"),
            None,
            "",
        )],
    );
    let poly_prog = compile_v2_with_reason(&poly, &vocab).expect("Poly Artifact compiles");
    assert!(poly_prog.supertypes.contains(&Supertype::Poly));
    assert!(poly_prog.card_types.contains(&CardType::Artifact));

    // `Elemental Instant — Fire`.
    let elem_inst = make_card(
        "normal",
        "Trial and Error",
        vec![face(
            "Trial and Error",
            "Elemental Instant \u{2014} Fire",
            Some("{R}{R}"),
            None,
            "Draw a card.",
        )],
    );
    let elem_prog = compile_v2_with_reason(&elem_inst, &vocab).expect("Elemental Instant");
    assert!(
        elem_prog
            .supplemental_subtypes
            .contains(&SupplementalSubtype::ElementalSpell)
    );
    assert!(elem_prog.card_types.contains(&CardType::Instant));
    assert!(
        elem_prog
            .supplemental_subtypes
            .contains(&SupplementalSubtype::Fire)
    );

    // `Creature — Turtle and/or Elephant` preserves BOTH CR creature subtypes + `AndOr`.
    let shell = make_card(
        "normal",
        "Shellephant",
        vec![face(
            "Shellephant",
            "Creature \u{2014} Turtle and/or Elephant",
            Some("{2}{G}"),
            Some(("3", "3")),
            "",
        )],
    );
    let shell_prog = compile_v2_with_reason(&shell, &vocab).expect("Shellephant compiles");
    assert_eq!(shell_prog.creature_subtypes.len(), 2);
    assert!(
        shell_prog
            .supplemental_subtypes
            .contains(&SupplementalSubtype::AndOr)
    );

    // `Basic Land — Cloud`, `Conspiracy — Secret Mission`, `Scariest Creature You'll Ever See`.
    let cloud = make_card(
        "normal",
        "Barry's Land",
        vec![face(
            "Barry's Land",
            "Basic Land \u{2014} Cloud",
            None,
            None,
            "",
        )],
    );
    let cloud_prog = compile_v2_with_reason(&cloud, &vocab).expect("Barry's Land compiles");
    assert!(
        cloud_prog
            .supplemental_subtypes
            .contains(&SupplementalSubtype::Cloud)
    );

    let secret = make_card(
        "normal",
        "Marchesa's Surprise Party",
        vec![face(
            "Marchesa's Surprise Party",
            "Conspiracy \u{2014} Secret Mission",
            None,
            None,
            "",
        )],
    );
    let secret_prog = compile_v2_with_reason(&secret, &vocab).expect("Conspiracy compiles");
    assert!(
        secret_prog
            .supplemental_subtypes
            .contains(&SupplementalSubtype::SecretMission)
    );

    let scariest = make_card(
        "normal",
        "B.F.M. Right",
        vec![face(
            "B.F.M. Right",
            "Scariest Creature You'll Ever See",
            Some("{B}"),
            Some(("99", "99")),
            "",
        )],
    );
    let scariest_prog = compile_v2_with_reason(&scariest, &vocab).expect("Scariest Creature");
    assert!(scariest_prog.card_types.contains(&CardType::Creature));
    assert!(
        scariest_prog
            .supplemental_subtypes
            .contains(&SupplementalSubtype::ScariestYoullEverSee)
    );

    // Fail-closed: wrong card-type scopes and unknown tokens must be rejected.
    for (name, tl, pt) in [
        ("Bad Type", "Widget", None),
        ("Bad Poly", "Poly Creature \u{2014} Wolf", Some(("2", "2"))),
        (
            "Bad Elemental",
            "Elemental Creature \u{2014} Wolf",
            Some(("2", "2")),
        ),
        (
            "Bad Summon Subtype",
            "Summon Flibbertigibbet",
            Some(("2", "2")),
        ),
        (
            "Bad Subtype",
            "Creature \u{2014} Flibbertigibbet",
            Some(("2", "2")),
        ),
        ("Wrong Scope Land", "Land \u{2014} Donkey", None),
        ("Wrong Scope Artifact", "Artifact \u{2014} Townsfolk", None),
        (
            "Wrong Scope Creature",
            "Creature \u{2014} Cloud",
            Some(("1", "1")),
        ),
    ] {
        let bad = make_card("normal", name, vec![face(name, tl, None, pt, "")]);
        assert!(
            compile_v2_with_reason(&bad, &vocab).is_err(),
            "{name} ({tl}) must fail closed"
        );
    }
}

#[test]
fn fractional_and_special_printed_pt_parse_losslessly_and_fail_closed() {
    let vocab = test_vocab();

    let cases = [
        (
            "Fraction Jackson",
            ("1", "1.5"),
            PrintedStat::Number(1.into()),
            PrintedStat::HalfInteger { halves: 3.into() },
        ),
        (
            "Assquatch",
            ("3.5", "3.5"),
            PrintedStat::HalfInteger { halves: 7.into() },
            PrintedStat::HalfInteger { halves: 7.into() },
        ),
        (
            "Half Creature",
            ("\u{00BD}", "-\u{00BD}"),
            PrintedStat::HalfInteger { halves: 1.into() },
            PrintedStat::HalfInteger {
                halves: (-1).into(),
            },
        ),
        (
            "Infinity Elemental",
            ("\u{221E}", "5"),
            PrintedStat::Infinity,
            PrintedStat::Number(5.into()),
        ),
        (
            "S.N.O.T.",
            ("*\u{00B2}", "*\u{00B2}"),
            PrintedStat::StarSquared,
            PrintedStat::StarSquared,
        ),
        (
            "Mystery Creature",
            ("?", "?"),
            PrintedStat::QuestionMark,
            PrintedStat::QuestionMark,
        ),
    ];

    for (name, (p_str, t_str), expected_p, expected_t) in cases {
        let c = make_card(
            "normal",
            name,
            vec![face(
                name,
                "Creature \u{2014} Wolf",
                Some("{2}"),
                Some((p_str, t_str)),
                "",
            )],
        );
        let prog = compile_v2_with_reason(&c, &vocab)
            .unwrap_or_else(|e| panic!("{name} ({p_str}/{t_str}) must compile: {e:?}"));
        let pt = prog
            .permanent()
            .and_then(|d| d.printed_pt.as_ref())
            .expect("printed_pt present");
        assert_eq!(pt.power, expected_p, "power mismatch for {name}");
        assert_eq!(pt.toughness, expected_t, "toughness mismatch for {name}");
    }

    // Fail-closed: non-half fractions and garbage P/T must be rejected.
    for bad_stat in ["1.25", "1.3", "abc", "1..5", "--1.5", ""] {
        let c = make_card(
            "normal",
            "Bad PT",
            vec![face(
                "Bad PT",
                "Creature \u{2014} Wolf",
                Some("{2}"),
                Some((bad_stat, "2")),
                "",
            )],
        );
        assert!(
            compile_v2_with_reason(&c, &vocab).is_err(),
            "bad P/T `{bad_stat}` must fail closed"
        );
    }
}
