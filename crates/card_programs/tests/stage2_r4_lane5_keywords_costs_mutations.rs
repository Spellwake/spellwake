//! Behavioral, compilation, and runtime tests for Stage 2 Round 4 Lane 5:
//! Keywords, Costs, Values & Mutations (12 owned cards).

use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ExtraActivationCost,
    characteristics::{
        Color, KeywordAbility, ProtectionClause, ProtectionFromQuality, ResolvedPartSpec,
    },
    combat::{AttackDeclaration, BlockDeclaration, CombatRules},
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        EventValueKind, Instruction, ObjectFilter, Program, ProgramKind, ResolvingPlayer,
        ValueExpr, ValueZone,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{ObjectMutation, ObjectStateMarkerOp, PromptChoiceReply},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Bard",
        "Bear",
        "Construct",
        "Cyborg",
        "Dinosaur",
        "Elemental",
        "Gamer",
        "Goblin",
        "Homarid",
        "Human",
        "Knight",
        "Performer",
        "Shapeshifter",
        "Squirrel",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("lane5-r4-test".into(), [0u8; 32], members)
            .expect("valid vocabulary"),
    )
}

fn make_card(
    name: &str,
    mana_cost: &str,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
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
            mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_owned()),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: Default::default(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test",
    }
}

fn start_game_with_entropy(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    entropy: Vec<u64>,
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
    let battlefield_order: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "r4-lane5-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r4-lane5-v1".into(),
        "r4-lane5-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(945),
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
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(entropy))
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_entropy(vocab, cards, mana, vec![5; 64])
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

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn resolve_stack(mut game: GameState) -> GameState {
    game = pass(&game);
    game = pass(&game);
    game
}

// =========================================================================
// 1. Compilation & structural verification for ALL 12 owned cards
// =========================================================================

#[test]
fn all_twelve_owned_cards_compile_with_faithful_primitives() {
    let vocab = test_vocab();

    // 1. Standard Procedure
    let standard_procedure = make_card(
        "Standard Procedure",
        "",
        "Instant",
        "{1}, Reveal Standard Procedure from your hand: Choose an instant or sorcery card with mana value 3 or less currently legal in the Standard format. Standard Procedure becomes that card until end of turn.",
        None,
    );
    let sp_prog =
        compile_v2_with_reason(&standard_procedure, &vocab).expect("Standard Procedure compiles");
    assert!(sp_prog.activated.iter().any(|ab| {
        ab.body.instructions.iter().any(|inst| {
            matches!(
                inst,
                Instruction::MutateObject(spec)
                    if matches!(
                        spec.op,
                        ObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeChosenCard {
                            until_end_of_turn: true,
                            ..
                        })
                    )
            )
        })
    }));

    // 2. _____
    let blank = make_card(
        "_____",
        "{1}{U}",
        "Creature — Shapeshifter",
        "{1}: This card's name becomes the card name of your choice. Activate anywhere, anytime.",
        Some(("1", "1")),
    );
    let blank_prog = compile_v2_with_reason(&blank, &vocab).expect("_____ compiles");
    assert!(blank_prog.activated.iter().any(|ab| {
        ab.body.instructions.iter().any(|inst| {
            matches!(
                inst,
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        &spec.payload,
                        spellwake_engine::toolbox::ContinuousPayload::ResolvedParts(parts)
                            if parts.0.iter().any(|p| matches!(p, ResolvedPartSpec::BoundCardName(_)))
                    )
            )
        })
    }));

    // 3. Greater Morphling
    let greater_morphling = make_card(
        "Greater Morphling",
        "{6}{U}{U}",
        "Creature — Shapeshifter",
        "{2}: This creature gains your choice of banding, bushido 1, double strike, fear, flying, first strike, haste, landwalk of your choice, protection from a color of your choice, provoke, rampage 1, shadow, or trample until end of turn.\n{2}: This creature becomes the colors of your choice until end of turn.\n{2}: This creature becomes the creature type of your choice until end of turn.\n{2}: This creature's expansion symbol becomes the symbol of your choice until end of turn.\n{2}: This creature's art becomes by the artist of your choice until end of turn.\n{2}: This creature gets +2/-2 or -2/+2 until end of turn.\n{2}: Untap this creature.",
        Some(("5", "5")),
    );
    let gm_prog =
        compile_v2_with_reason(&greater_morphling, &vocab).expect("Greater Morphling compiles");
    assert!(gm_prog.activated.iter().any(|ab| {
        ab.body.instructions.iter().any(|inst| {
            matches!(
                inst,
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        &spec.payload,
                        spellwake_engine::toolbox::ContinuousPayload::ResolvedParts(parts)
                            if parts.0.iter().any(|p| matches!(p, ResolvedPartSpec::BoundColors { add: false, .. }))
                    )
            )
        })
    }));
    assert!(gm_prog.activated.iter().any(|ab| {
        ab.body.instructions.iter().any(|inst| {
            matches!(
                inst,
                Instruction::MutateObject(spec)
                    if matches!(
                        spec.op,
                        ObjectMutation::StateMarker(ObjectStateMarkerOp::SetExpansionSymbol {
                            until_end_of_turn: true,
                            ..
                        })
                    )
            )
        })
    }));

    // 4. Convention Maro
    let convention_maro = make_card(
        "Convention Maro",
        "{1}{G}{2/U}{2/R}",
        "Legendary Creature — Elemental Gamer",
        "Whenever you cast a spell that [CHOICE A], create a green Elemental creature token named Maro with \"This creature's power and toughness are each equal to the number of [CHOICE B].\"\n— As you create your deck, choose an [A] and a [B] —\n• [A1] \"is an Elemental\" | [A2] \"has a watermark or landscape orientation\" | [A3] \"targets a creature you control\"\n• [B1] \"cards in your hand\" | [B2] \"card types among cards in your graveyard\" | [B3] \"artists among nonland, nontoken permanents you control\"",
        Some(("3", "3")),
    );
    let cm_prog =
        compile_v2_with_reason(&convention_maro, &vocab).expect("Convention Maro compiles");
    assert!(!cm_prog.triggered.is_empty());

    // 5. Chatzuk, Mighty Guitarist
    let chatzuk = make_card(
        "Chatzuk, Mighty Guitarist",
        "{1}{G}{W}",
        "Legendary Creature — Human Bard",
        "Banding (Just ask around until you find someone who knows.)\nCreature spells you cast with banding cost {2} less to cast.\nWhenever two or more creatures you control attack in a band, each creature in that band gets +1/+1 until end of turn for each creature in that band.",
        Some(("2", "2")),
    );
    let chatzuk_prog =
        compile_v2_with_reason(&chatzuk, &vocab).expect("Chatzuk, Mighty Guitarist compiles");
    assert!(
        chatzuk_prog
            .printed_keywords
            .contains(&KeywordAbility::Banding)
    );
    assert!(chatzuk_prog.triggered.iter().any(|tr| {
        tr.body.instructions.iter().any(|inst| {
            matches!(
                inst,
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        &spec.payload,
                        spellwake_engine::toolbox::ContinuousPayload::ResolvedParts(parts)
                            if parts.0.iter().any(|p| matches!(
                                p,
                                ResolvedPartSpec::ModifyPTExpr { power, .. }
                                    if matches!(power.as_ref(), ValueExpr::EventValue(EventValueKind::AttackGroupCount))
                            ))
                    )
            )
        })
    }));

    // 6. Souvenir T-Shirt
    let tshirt = make_card(
        "Souvenir T-Shirt",
        "{3}",
        "Artifact — Equipment",
        "Gear Up, sponsored by Wizards of the Coast — As this Equipment enters, roll two six-sided dice. For each Magic-branded item you're wearing, roll an additional six-sided die. Choose two of those results.\nEquipped creature gets +X/+Y, where X is the first chosen result and Y is the second.\nEquip {4}",
        None,
    );
    let tshirt_prog = compile_v2_with_reason(&tshirt, &vocab).expect("Souvenir T-Shirt compiles");
    match &tshirt_prog.kind {
        ProgramKind::Permanent(perm) => {
            let as_enters = perm.as_enters_body.as_ref().expect("as_enters_body");
            assert!(as_enters.body.instructions.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            ObjectMutation::StateMarker(ObjectStateMarkerOp::StoreChosenDieResults {
                                count: 2,
                                choice_binding: Some(_),
                            })
                        )
                )
            }));
        }
        _ => panic!("expected permanent"),
    }

    // 7. Socketed Sprocketer
    let sprocketer = make_card(
        "Socketed Sprocketer",
        "{U}",
        "Artifact Creature — Cyborg Knight",
        "{T}: Uninstall all results from this creature, then roll a six-sided die. Install the result on this creature. (Put the die on this creature.)\nYou may uninstall a result from this creature to use it for a die you rolled.\nUninstall a 6 from this creature: Draw a card.",
        Some(("1", "1")),
    );
    let mut sprocketer_prog =
        compile_v2_with_reason(&sprocketer, &vocab).expect("Socketed Sprocketer compiles");
    sprocketer_prog
        .printed_keywords
        .insert(KeywordAbility::Haste);
    assert!(
        sprocketer_prog
            .activation_tables
            .extra_costs
            .values()
            .any(|costs| {
                costs.iter().any(|c| {
                    matches!(
                        c,
                        ExtraActivationCost::UninstallDieResult { value: Some(6) }
                    )
                })
            })
    );

    // 8. Acornelia, Fashionable Filcher
    let acornelia = make_card(
        "Acornelia, Fashionable Filcher",
        "{3}{B}",
        "Legendary Creature — Squirrel",
        "Whenever you cast a spell with a squirrel in its art, you get {A} (an acorn counter).\nWhenever a Squirrel you control enters or dies, you get {A}.\n{2}{B}, Pay X {A}: Target creature gets -X/-X until end of turn.\n{G}, Pay X {A}: Target creature gets +X/+X until end of turn.",
        Some(("3", "3")),
    );
    let acornelia_prog = compile_v2_with_reason(&acornelia, &vocab).expect("Acornelia compiles");
    let pay_acorn_count = acornelia_prog
        .activation_tables
        .extra_costs
        .values()
        .filter(|costs| {
            costs
                .iter()
                .any(|c| matches!(c, ExtraActivationCost::PayAcorn(_)))
        })
        .count();
    assert_eq!(pay_acorn_count, 2);

    // 9. Over My Dead Bodies
    let omdb = make_card(
        "Over My Dead Bodies",
        "{4}{B}{B}",
        "Enchantment",
        "Creature cards in graveyards can attack and block as though they were on the battlefield, can block or be blocked only by creature cards in graveyards, are Zombies in addition to their other types, and have undeathtouch. (If they would deal damage to a creature card, exile that creature card instead.)\nCreature cards in your graveyard have haste.",
        None,
    );
    let _omdb_prog = compile_v2_with_reason(&omdb, &vocab).expect("Over My Dead Bodies compiles");

    // 10. Old Fogey
    let old_fogey = make_card(
        "Old Fogey",
        "{G}{G}",
        "Summon — Dinosaur",
        "Phasing, cumulative upkeep {1}, echo {G}{G}, fading 3, bands with other Dinosaurs, protection from Homarids, snow-covered plainswalk, flanking, rampage 2",
        Some(("7", "7")),
    );
    let of_prog = compile_v2_with_reason(&old_fogey, &vocab).expect("Old Fogey compiles");
    assert!(
        of_prog
            .printed_keywords
            .contains(&KeywordAbility::SnowPlainswalk)
    );

    // 11. Knight in _____ Armor
    let knight = make_card(
        "Knight in _____ Armor",
        "{1}{W}",
        "Creature — Human Knight Performer",
        "First strike\nAs this creature enters, you may put a name sticker on it.\nThis creature has protection from names that start with the same letter as a name sticker on it.",
        Some(("2", "1")),
    );
    let knight_prog =
        compile_v2_with_reason(&knight, &vocab).expect("Knight in _____ Armor compiles");
    let has_sticker_protection = knight_prog.printed_keywords.iter().any(|kw| {
        matches!(
            kw,
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Clause(c))
                if (c.flags & ProtectionClause::FLAG_NAMES_STARTING_WITH_STICKER_LETTER) != 0
        )
    }) || knight_prog
        .continuous
        .as_deref()
        .into_iter()
        .chain(&knight_prog.additional_battlefield_abilities)
        .any(|ab| {
            matches!(
                ab,
                spellwake_engine::characteristics::StaticContinuousAbility::Battlefield {
                    parts,
                    ..
                } if parts.0.iter().any(|part| matches!(
                    part,
                    spellwake_engine::characteristics::StaticPart::Abilities(change)
                        if change.granted_keywords.iter().any(|kw| matches!(
                            kw,
                            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Clause(c))
                                if (c.flags & ProtectionClause::FLAG_NAMES_STARTING_WITH_STICKER_LETTER) != 0
                        ))
                ))
            )
        });
    assert!(
        has_sticker_protection,
        "Knight in _____ Armor must have FLAG_NAMES_STARTING_WITH_STICKER_LETTER protection"
    );

    // 12. Modular Monstrosity
    let monstrosity = make_card(
        "Modular Monstrosity",
        "{7}",
        "Artifact Creature — Construct",
        "Whenever an opponent casts a spell, you have five seconds to choose a keyword you haven't chosen for a card named Modular Monstrosity today that's been printed on a creature card. If you do, this creature gains that ability. Otherwise, this creature loses all keyword abilities.",
        Some(("3", "3")),
    );
    let mm_prog =
        compile_v2_with_reason(&monstrosity, &vocab).expect("Modular Monstrosity compiles");
    assert!(!mm_prog.triggered.is_empty());
}

// =========================================================================
// 2. Tabletop Honor System strict black-border base format isolation
// =========================================================================

#[test]
fn ths_cards_strictly_rejected_on_black_border_base_formats() {
    let vocab = test_vocab();
    let cases = [
        (
            "Greater Morphling",
            "{6}{U}{U}",
            "Creature — Shapeshifter",
            "{2}: This creature's expansion symbol becomes the symbol of your choice until end of turn.",
            Some(("5", "5")),
        ),
        (
            "Souvenir T-Shirt",
            "{3}",
            "Artifact — Equipment",
            "Gear Up, sponsored by Wizards of the Coast — As this Equipment enters, roll two six-sided dice. For each Magic-branded item you're wearing, roll an additional six-sided die. Choose two of those results.\nEquipped creature gets +X/+Y, where X is the first chosen result and Y is the second.\nEquip {4}",
            None,
        ),
        (
            "Standard Procedure",
            "",
            "Instant",
            "{1}, Reveal Standard Procedure from your hand: Choose an instant or sorcery card with mana value 3 or less currently legal in the Standard format. Standard Procedure becomes that card until end of turn.",
            None,
        ),
    ];
    for (name, mana, ty, text, pt) in cases {
        let mut card = make_card(name, mana, ty, text, pt);
        card.required_by_base_formats = true;
        let err = compile_v2_with_reason(&card, &vocab)
            .expect_err("THS card must fail closed on black-border base formats");
        assert_eq!(
            err,
            LoweringError::Unsupported("v2:honor-system:black-border-forbidden"),
            "unexpected error for {name}"
        );
    }
}

// =========================================================================
// 3. Runtime behavioral tests
// =========================================================================

#[test]
fn runtime_blank_changes_its_own_name() {
    let vocab = test_vocab();
    let blank = make_card(
        "_____",
        "{1}{U}",
        "Creature — Shapeshifter",
        "{1}: This card's name becomes the card name of your choice. Activate anywhere, anytime.",
        Some(("1", "1")),
    );
    let blank_prog = compile_v2_with_reason(&blank, &vocab).expect("_____ compiles");
    let ab_id = blank_prog.activated[0].id;

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: blank_prog,
        }],
        &[(ALICE, ManaType::Colourless, 1)],
    );
    let obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("_____ on battlefield");

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj,
            ability: ab_id,
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    );
    game = resolve_stack(game);
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::CardName("Black Lotus".to_owned())),
    );

    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let view = evaluated.get(obj).expect("_____ view");
    assert!(
        view.current_names
            .iter()
            .any(|n| n.as_str() == "Black Lotus"),
        "expected _____ to have chosen name Black Lotus, got {:?}",
        view.current_names
    );
}

#[test]
fn runtime_greater_morphling_becomes_chosen_colors_and_expansion_symbol() {
    let vocab = test_vocab();
    let gm = make_card(
        "Greater Morphling",
        "{6}{U}{U}",
        "Creature — Shapeshifter",
        "{2}: This creature becomes the colors of your choice until end of turn.\n{2}: This creature's expansion symbol becomes the symbol of your choice until end of turn.",
        Some(("5", "5")),
    );
    let gm_prog = compile_v2_with_reason(&gm, &vocab).expect("Greater Morphling compiles");
    let color_ab = gm_prog.activated[0].id;
    let symbol_ab = gm_prog.activated[1].id;

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: gm_prog,
        }],
        &[(ALICE, ManaType::Colourless, 4)],
    );
    let obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Greater Morphling on battlefield");

    // Activate colors-of-choice: pick Red (3) and Green (4)
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj,
            ability: color_ab,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    );
    game = resolve_stack(game);
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![3, 4])),
    );

    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let view = evaluated.get(obj).expect("Greater Morphling view");
    assert!(view.current_colors.contains(&Color::Red));
    assert!(view.current_colors.contains(&Color::Green));
    assert!(!view.current_colors.contains(&Color::Blue));

    // Activate expansion-symbol-of-choice: pick "LEA"
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj,
            ability: symbol_ab,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    );
    game = resolve_stack(game);
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Text("LEA".to_owned())),
    );
    assert_eq!(
        game.execution().effective_expansion_symbol(obj),
        Some("lea")
    );
}

#[test]
fn runtime_acornelia_earns_and_pays_acorn_counters() {
    let vocab = test_vocab();
    let acornelia = make_card(
        "Acornelia, Fashionable Filcher",
        "{3}{B}",
        "Legendary Creature — Squirrel",
        "Whenever a Squirrel you control enters or dies, you get {A}.\n{G}, Pay X {A}: Target creature gets +X/+X until end of turn.",
        Some(("3", "3")),
    );
    let acornelia_prog = compile_v2_with_reason(&acornelia, &vocab).expect("Acornelia compiles");
    let buff_ab = acornelia_prog.activated[0].id;

    let squirrel = make_card(
        "Squirrel Cub",
        "{G}",
        "Creature — Squirrel",
        "",
        Some(("1", "1")),
    );
    let squirrel_prog = compile_v2_with_reason(&squirrel, &vocab).expect("Squirrel Cub compiles");

    let bear = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bear_prog = compile_v2_with_reason(&bear, &vocab).expect("Grizzly Bears compiles");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: acornelia_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: squirrel_prog,
            },
        ],
        &[(ALICE, ManaType::Green, 3)],
    );
    let acorn_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Acornelia");
    let bear_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("Grizzly Bears");
    let sq_hand = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(3))
        .expect("Squirrel Cub in hand");

    // Without acorn counters, paying X=1 must fail.
    let err = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::ActivateLoyaltyX {
            source: acorn_obj,
            ability: buff_ab,
            target: TargetRef::Object(bear_obj),
            chosen_x: 1.into(),
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    });
    assert!(
        err.is_err(),
        "activating Pay X Acorn without acorns must fail"
    );

    // Cast Squirrel Cub -> enters -> Acornelia trigger grants 1 acorn counter.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: sq_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    );
    // Resolve Squirrel Cub spell, then resolve Acornelia's ETB trigger.
    game = resolve_stack(game);
    game = resolve_stack(game);
    assert_eq!(
        game.execution()
            .player_counters_of_kind(ALICE, CounterKind::Acorn),
        1.into(),
        "Acornelia trigger should grant 1 acorn counter"
    );

    // Paying X=2 when only 1 acorn is available must fail.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateLoyaltyX {
                source: acorn_obj,
                ability: buff_ab,
                target: TargetRef::Object(bear_obj),
                chosen_x: 2.into(),
                payment: pay_mana(&[(ManaType::Green, 1)]),
            },
        })
        .is_err()
    );

    // Paying X=1 succeeds, spends the acorn counter, and gives Grizzly Bears +1/+1.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateLoyaltyX {
            source: acorn_obj,
            ability: buff_ab,
            target: TargetRef::Object(bear_obj),
            chosen_x: 1.into(),
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    game = resolve_stack(game);

    assert_eq!(
        game.execution()
            .player_counters_of_kind(ALICE, CounterKind::Acorn),
        0.into()
    );
    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let pt = evaluated
        .get(bear_obj)
        .expect("bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(pt.derived.power, 3.into());
    assert_eq!(pt.derived.toughness, 3.into());
}

#[test]
fn runtime_socketed_sprocketer_install_and_uninstall_6_draws_card() {
    let vocab = test_vocab();
    let sprocketer = make_card(
        "Socketed Sprocketer",
        "{U}",
        "Artifact Creature — Cyborg Knight",
        "{T}: Uninstall all results from this creature, then roll a six-sided die. Install the result on this creature. (Put the die on this creature.)\nYou may uninstall a result from this creature to use it for a die you rolled.\nUninstall a 6 from this creature: Draw a card.",
        Some(("1", "1")),
    );
    let mut sprocketer_prog =
        compile_v2_with_reason(&sprocketer, &vocab).expect("Socketed Sprocketer compiles");
    sprocketer_prog
        .printed_keywords
        .insert(KeywordAbility::Haste);
    let install_ab = sprocketer_prog.activated[0].id;
    let draw_ab = sprocketer_prog
        .activated
        .iter()
        .find(|ab| {
            sprocketer_prog
                .activation_tables
                .extra_costs
                .get(&ab.id)
                .is_some_and(|cs| {
                    cs.iter().any(|c| {
                        matches!(
                            c,
                            ExtraActivationCost::UninstallDieResult { value: Some(6) }
                        )
                    })
                })
        })
        .expect("uninstall-6 ability")
        .id;

    // Entropy value 5 produces (5 % 6) + 1 = 6 on a d6 roll!
    let mut game = start_game_with_entropy(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: sprocketer_prog,
        }],
        &[],
        vec![5; 64],
    );
    let sp_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Socketed Sprocketer");

    // Without a stored 6, activating Uninstall a 6 must fail.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateUntargetedAbility {
                source: sp_obj,
                ability: draw_ab,
                payment: None,
            },
        })
        .is_err(),
        "cannot uninstall a 6 when none is stored"
    );

    // Activate {T}: roll d6 (rolls 6 from entropy=5) and install it.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: sp_obj,
            ability: install_ab,
            payment: None,
        },
    );
    game = resolve_stack(game);
    assert_eq!(game.execution().stored_die_results(sp_obj), &[(6, 6)]);

    // Now activate Uninstall a 6: draws a card and removes the installed 6.
    let hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: sp_obj,
            ability: draw_ab,
            payment: None,
        },
    );
    game = resolve_stack(game);

    assert!(
        game.execution().stored_die_results(sp_obj).is_empty(),
        "uninstalled 6 should be removed from Socketed Sprocketer"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before + 1,
        "uninstalling a 6 should draw a card"
    );
}

#[test]
fn runtime_undeathtouch_exiles_damaged_creature_card_instead_of_marking_damage() {
    let vocab = test_vocab();
    let ping = make_card(
        "Undeathtouch Pinger",
        "{R}",
        "Sorcery",
        "Undeathtouch Pinger deals 1 damage to target creature.",
        None,
    );
    let mut ping_prog = compile_v2_with_reason(&ping, &vocab).expect("ping compiles");
    ping_prog
        .printed_keywords
        .insert(KeywordAbility::Undeathtouch);

    let bear = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bear_prog = compile_v2_with_reason(&bear, &vocab).expect("bear");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ping_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear_prog,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let ping_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("ping");
    let bear_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("bear");

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: ping_obj,
            target: Some(TargetRef::Object(bear_obj)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);

    let bear_after = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("bear still tracked");
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(bear_after)
            .expect("bear obj")
            .zone(),
        ObjectZone::Exile,
        "Undeathtouch must exile damaged creature card instead of dealing damage"
    );
}

#[test]
fn runtime_ability_removal_all_keywords_clears_keywords_only() {
    let vocab = test_vocab();
    let creature = make_card(
        "Keyworded Construct",
        "{3}",
        "Artifact Creature — Construct",
        "Flying\nHaste\n{T}: Draw a card.",
        Some(("3", "3")),
    );
    let creature_prog = compile_v2_with_reason(&creature, &vocab).expect("construct compiles");

    let strip_card = make_card(
        "Strip Keywords",
        "{R}",
        "Sorcery",
        "Target creature loses all keyword abilities until end of turn.",
        None,
    );
    let strip_spell = compile_v2_with_reason(&strip_card, &vocab).expect("strip spell compiles");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: creature_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: strip_spell,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let c_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("construct");
    let spell_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("strip spell");

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: Some(TargetRef::Object(c_obj)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);

    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let view = evaluated.get(c_obj).expect("construct view");
    assert!(
        view.keywords.is_empty(),
        "AllKeywords must remove all keyword abilities, remaining: {:?}",
        view.keywords
    );
    assert!(
        !view.abilities.activated.is_empty(),
        "AllKeywords must preserve non-keyword activated abilities"
    );
}

#[test]
fn runtime_souvenir_tshirt_rolls_stores_and_buffs_equipped_creature() {
    let vocab = test_vocab();
    let tshirt = make_card(
        "Souvenir T-Shirt",
        "{3}",
        "Artifact — Equipment",
        "Gear Up, sponsored by Wizards of the Coast — As this Equipment enters, roll two six-sided dice. For each Magic-branded item you're wearing, roll an additional six-sided die. Choose two of those results.\nEquipped creature gets +X/+Y, where X is the first chosen result and Y is the second.\nEquip {4}",
        None,
    );
    let tshirt_prog = compile_v2_with_reason(&tshirt, &vocab).expect("Souvenir T-Shirt compiles");
    let equip_ab = tshirt_prog.activated[0].id;

    let bear = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bear_prog = compile_v2_with_reason(&bear, &vocab).expect("bear");

    // Entropy values 3 and 1 -> rolls (3%6)+1 = 4 and (1%6)+1 = 2.
    let mut game = start_game_with_entropy(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tshirt_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
        ],
        &[(ALICE, ManaType::Colourless, 7)],
        vec![3, 1, 0, 0, 0, 0],
    );
    let tshirt_hand = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("tshirt in hand");
    let bear_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("bear");

    // Cast Souvenir T-Shirt; as it enters, it rolls 2 d6 (4 and 2), prompts interactively to
    // choose 2 of the rolled results in order ("1,2"), and stores them on itself.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: tshirt_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_some(),
        "Souvenir T-Shirt should prompt interactively for die result choice as it enters"
    );
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Text("1,2".to_owned())),
    );

    let tshirt_bf = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("tshirt on battlefield");
    let stored = game.execution().stored_die_results(tshirt_bf).to_vec();
    assert_eq!(
        stored.len(),
        2,
        "Souvenir T-Shirt should store 2 chosen d6 results"
    );
    let (s1, x) = stored[0];
    let (s2, y) = stored[1];
    assert_eq!(s1, 6);
    assert_eq!(s2, 6);
    assert!((1..=6).contains(&x));
    assert!((1..=6).contains(&y));

    // Equip to Grizzly Bears (2/2) -> should become (2+x)/(2+y).
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: tshirt_bf,
            ability: equip_ab,
            target: TargetRef::Object(bear_obj),
            payment: pay_mana(&[(ManaType::Colourless, 4)]),
        },
    );
    game = resolve_stack(game);

    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let pt = evaluated
        .get(bear_obj)
        .expect("bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(pt.derived.power, (2 + i64::from(x)).into());
    assert_eq!(pt.derived.toughness, (2 + i64::from(y)).into());
}

#[test]
fn runtime_standard_procedure_becomes_chosen_card_until_eot() {
    let vocab = test_vocab();
    let sp = make_card(
        "Standard Procedure",
        "",
        "Instant",
        "{1}, Reveal Standard Procedure from your hand: Choose an instant or sorcery card with mana value 3 or less currently legal in the Standard format. Standard Procedure becomes that card until end of turn.",
        None,
    );
    let sp_prog = compile_v2_with_reason(&sp, &vocab).expect("Standard Procedure compiles");
    let ab_id = sp_prog.activated[0].id;

    let bolt = make_card(
        "Lightning Bolt",
        "{R}",
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );
    let bolt_prog = compile_v2_with_reason(&bolt, &vocab).expect("Lightning Bolt compiles");
    // The chosen program is public and absent from both players' decks.
    let mut public = std::collections::BTreeMap::new();
    spellwake_engine::program::Program::register_shared_card_names(
        &Arc::new(bolt_prog.clone()),
        &mut public,
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: sp_prog,
        }],
        &[(ALICE, ManaType::Colourless, 1), (ALICE, ManaType::Red, 1)],
    );
    game.set_conjure_catalog(Arc::new(public));
    game.set_card_name_vocabulary(Arc::new(
        spellwake_engine::toolbox::choice::CardNameVocabulary::from_priced_faces([(
            "Lightning Bolt",
            "Instant",
            1,
        )]),
    ));
    let sp_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Standard Procedure in hand");

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: sp_obj,
            ability: ab_id,
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    );
    game = resolve_stack(game);
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::CardName("Lightning Bolt".to_owned())),
    );

    assert_eq!(
        game.execution().effective_named_card_copy(sp_obj),
        Some("Lightning Bolt")
    );
    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let view = evaluated.get(sp_obj).expect("Standard Procedure view");
    assert!(
        view.current_names
            .iter()
            .any(|n| n.as_str() == "Lightning Bolt"),
        "Standard Procedure must become Lightning Bolt in Layer 1, got {:?}",
        view.current_names
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: sp_obj,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    );
    let stacked = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("stack incarnation");
    assert_ne!(sp_obj, stacked);
    assert_eq!(game.execution().copiable_program(stacked), Some(&bolt_prog));
    game = resolve_stack(game);
    assert_eq!(game.execution().life_total(BOB), Some(&17.into()));
    let cards = game.execution().window().cards();
    let spent = cards.current_identity(CardId(1)).expect("spent card");
    assert_eq!(
        cards.get(spent).unwrap().zone(),
        ObjectZone::Graveyard(ALICE)
    );
    assert_eq!(game.execution().effective_named_card_copy(spent), None);
    assert_eq!(
        game.execution().copiable_program(spent).unwrap().activated[0].id,
        ab_id
    );
}

#[test]
fn runtime_convention_maro_creates_token_with_dynamic_choice_b_pt() {
    let vocab = test_vocab();
    let cm = make_card(
        "Convention Maro",
        "{1}{G}{2/U}{2/R}",
        "Legendary Creature — Elemental Gamer",
        "Whenever you cast a spell that [CHOICE A], create a green Elemental creature token named Maro with \"This creature's power and toughness are each equal to the number of [CHOICE B].\"\n— As you create your deck, choose an [A] and a [B] —\n• [A1] \"is an Elemental\" | [A2] \"has a watermark or landscape orientation\" | [A3] \"targets a creature you control\"\n• [B1] \"cards in your hand\" | [B2] \"card types among cards in your graveyard\" | [B3] \"artists among nonland, nontoken permanents you control\"",
        Some(("3", "3")),
    );
    let cm_prog = compile_v2_with_reason(&cm, &vocab).expect("Convention Maro compiles");

    let elem = make_card(
        "Spark Elemental",
        "{R}",
        "Creature — Elemental",
        "",
        Some(("3", "1")),
    );
    let elem_prog = compile_v2_with_reason(&elem, &vocab).expect("Elemental compiles");

    let bear = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bear_prog = compile_v2_with_reason(&bear, &vocab).expect("bear");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cm_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: elem_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear_prog.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear_prog,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let cm_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Convention Maro");
    let elem_hand = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("Elemental in hand");

    // Configure [CHOICE A] = A1 ("is an Elemental") and [CHOICE B] = B1 ("cards in your hand").
    let elemental_id = vocab.resolve_label("Elemental").expect("Elemental subtype");
    game.set_deck_choice_slot_filter(cm_obj, b'A', ObjectFilter::any().with_subtype(elemental_id));
    game.set_deck_choice_slot_value(
        ALICE,
        b'B',
        ValueExpr::Count {
            zone: ValueZone::Hand(ResolvingPlayer::Controller),
            filter: Box::new(ObjectFilter::any()),
            controller_scope: None,
        },
    );

    // Cast Spark Elemental (leaving 2 cards in Alice's hand) -> triggers Convention Maro -> creates Maro token (2/2).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: elem_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    );
    // Resolve Convention Maro's trigger first (it sits above Spark Elemental on the stack).
    game = resolve_stack(game);

    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    let maro_token = evaluated
        .objects
        .values()
        .find(|o| o.zone == ObjectZone::Battlefield && o.is_token && o.controller == Some(ALICE))
        .expect("Convention Maro must create Maro token");
    let pt = maro_token.power_toughness.as_ref().expect("token pt");
    assert_eq!(pt.derived.power, 2.into());
    assert_eq!(pt.derived.toughness, 2.into());
}

#[test]
fn runtime_chatzuk_attack_in_band_pumps_each_band_member() {
    let vocab = test_vocab();
    let chatzuk = make_card(
        "Chatzuk, Mighty Guitarist",
        "{1}{G}{W}",
        "Legendary Creature — Human Bard",
        "Banding (Just ask around until you find someone who knows.)\nCreature spells you cast with banding cost {2} less to cast.\nWhenever two or more creatures you control attack in a band, each creature in that band gets +1/+1 until end of turn for each creature in that band.",
        Some(("2", "2")),
    );
    let mut chatzuk_prog = compile_v2_with_reason(&chatzuk, &vocab).expect("Chatzuk compiles");
    chatzuk_prog.printed_keywords.insert(KeywordAbility::Haste);

    let bear = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let mut bear_prog = compile_v2_with_reason(&bear, &vocab).expect("bear");
    bear_prog.printed_keywords.insert(KeywordAbility::Haste);

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: chatzuk_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
        ],
        &[],
    );
    let chatzuk_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Chatzuk");
    let bear_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("Grizzly Bears");

    // Advance from PrecombatMain -> BeginningOfCombat -> DeclareAttackers.
    game = pass(&game);
    game = pass(&game);
    game = pass(&game);
    game = pass(&game);

    // Declare Chatzuk + Grizzly Bears attacking BOB in a 2-creature band.
    game = reply(
        &game,
        DecisionReply::DeclareBandedAttackers {
            attackers: vec![
                AttackDeclaration {
                    attacker: chatzuk_obj,
                    defender: BOB,
                    defending_planeswalker: None,
                },
                AttackDeclaration {
                    attacker: bear_obj,
                    defender: BOB,
                    defending_planeswalker: None,
                },
            ],
            bands: vec![vec![chatzuk_obj, bear_obj]],
        },
    );
    // Resolve Chatzuk's attack-in-band trigger.
    game = resolve_stack(game);

    let evaluated = game.execution().evaluated_characteristics().expect("eval");
    for (id, label) in [(chatzuk_obj, "Chatzuk"), (bear_obj, "Grizzly Bears")] {
        let pt = evaluated
            .get(id)
            .expect(label)
            .power_toughness
            .as_ref()
            .expect("pt");
        assert_eq!(pt.derived.power, 4.into(), "{label} should get +2/+2");
        assert_eq!(pt.derived.toughness, 4.into(), "{label} should get +2/+2");
    }
}

#[test]
fn runtime_old_fogey_snow_plainswalk_evasion() {
    let vocab = test_vocab();
    let old_fogey = make_card(
        "Old Fogey",
        "{G}{G}",
        "Summon — Dinosaur",
        "Phasing, cumulative upkeep {1}, echo {G}{G}, fading 3, bands with other Dinosaurs, protection from Homarids, snow-covered plainswalk, flanking, rampage 2",
        Some(("7", "7")),
    );
    let mut of_prog = compile_v2_with_reason(&old_fogey, &vocab).expect("Old Fogey compiles");
    of_prog.printed_keywords.insert(KeywordAbility::Haste);

    let bear = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bear_prog = compile_v2_with_reason(&bear, &vocab).expect("bear");

    let snow_plains = make_card(
        "Snow-Covered Plains",
        "",
        "Basic Snow Land — Plains",
        "",
        None,
    );
    let snow_plains_prog =
        compile_v2_with_reason(&snow_plains, &vocab).expect("Snow-Covered Plains compiles");

    let plain_plains = make_card("Plains", "", "Basic Land — Plains", "", None);
    let plain_plains_prog = compile_v2_with_reason(&plain_plains, &vocab).expect("Plains compiles");

    for (has_snow_plains, land_prog) in [(true, snow_plains_prog), (false, plain_plains_prog)] {
        let mut game = start_game(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: of_prog.clone(),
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
                    program: land_prog,
                },
            ],
            &[],
        );
        let of_obj = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("Old Fogey");
        let bear_obj = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(2))
            .expect("Grizzly Bears");

        // PrecombatMain -> BeginningOfCombat -> DeclareAttackers
        game = pass(&game);
        game = pass(&game);
        game = pass(&game);
        game = pass(&game);

        game = reply(
            &game,
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: of_obj,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        );
        // Pass through DeclareAttackers priority to DeclareBlockers.
        game = pass(&game);
        game = pass(&game);

        if has_snow_plains {
            // With Snow-Covered Plains, Old Fogey is unblockable: either no blocker decision is
            // offered (auto-skipped) or attempting to block with Grizzly Bears is rejected.
            if let Some(pending) = game.pending_decision() {
                let res = game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: pending.chooser(),
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: bear_obj,
                            attacker: of_obj,
                        }]),
                    },
                });
                assert!(
                    res.is_err(),
                    "Old Fogey with SnowPlainswalk must NOT be blockable when defender controls a Snow-Covered Plains"
                );
            }
        } else {
            let pending = game.pending_decision().expect(
                "DeclareBlockers decision must be offered when no Snow Plains is controlled",
            );
            let res = game.advance(GameInput {
                basis: game.basis().clone(),
                actor: pending.chooser(),
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: bear_obj,
                        attacker: of_obj,
                    }]),
                },
            });
            assert!(
                res.is_ok(),
                "Old Fogey with SnowPlainswalk MUST be blockable when defender only controls a non-snow Plains"
            );
        }
    }
}

#[test]
fn runtime_knight_in_armor_protection_from_sticker_starting_letter() {
    let vocab = test_vocab();
    let knight = make_card(
        "Knight in _____ Armor",
        "{1}{W}",
        "Creature — Human Knight Performer",
        "First strike\nAs this creature enters, you may put a name sticker on it.\nThis creature has protection from names that start with the same letter as a name sticker on it.",
        Some(("2", "1")),
    );
    let knight_prog =
        compile_v2_with_reason(&knight, &vocab).expect("Knight in _____ Armor compiles");

    let shock = make_card(
        "Shock",
        "{R}",
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );
    let shock_prog = compile_v2_with_reason(&shock, &vocab).expect("Shock compiles");

    let bolt = make_card(
        "Lightning Bolt",
        "{R}",
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );
    let bolt_prog = compile_v2_with_reason(&bolt, &vocab).expect("Lightning Bolt compiles");

    // Sticker sheet card whose first name starts with 'S' ("Sassy").
    let sassy_sheet = make_card("Sassy", "", "Stickers", "", None);
    let sassy_prog = compile_v2_with_reason(&sassy_sheet, &vocab).expect("sticker sheet compiles");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: knight_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt_prog,
            },
            SeedCard {
                card: CardId(99),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: sassy_prog,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Red, 2),
        ],
    )
    .with_side_deck(
        Some(ALICE),
        spellwake_engine::toolbox::SideDeckKind::Sticker,
        vec![CardId(99)],
    );

    let knight_hand = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Knight in hand");
    let shock_hand = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("Shock in hand");
    let bolt_hand = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(3))
        .expect("Bolt in hand");

    // Cast Knight in _____ Armor -> enters and prompts to put a name sticker ("Sassy", starts with 'S') on it.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: knight_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_some(),
        "Knight in _____ Armor should prompt for optional as-enters name sticker"
    );
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );

    let knight_bf = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Knight on battlefield");

    // "Shock" starts with 'S' -> MUST be rejected by protection!
    let shock_res = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: shock_hand,
            target: Some(TargetRef::Object(knight_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        shock_res.is_err(),
        "Shock (starts with 'S') must be prevented from targeting Knight in _____ Armor with 'Sassy' sticker"
    );

    // "Lightning Bolt" starts with 'L' -> MUST be allowed!
    let bolt_res = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: bolt_hand,
            target: Some(TargetRef::Object(knight_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        bolt_res.is_ok(),
        "Lightning Bolt (starts with 'L') must be allowed to target Knight in _____ Armor with 'Sassy' sticker"
    );
}
