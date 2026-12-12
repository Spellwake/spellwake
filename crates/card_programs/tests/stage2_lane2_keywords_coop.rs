//! Behavioral and fail-closed tests for Stage 2 Lane 2:
//! 1. Silver-border/Un-set protection qualities (`WordCountInName`, `BlackBorders`, `Watermarks`,
//!    `CollectorNumberParity`, `DieRolls`, `ArtistOfYourChoice`) and `PrintingMetadata`.
//! 2. Playtest and Un-set keywords (`Nimble`, `AlphaStrike`, `ArtMenace`, `ArtRampage`, `Tantrum`,
//!    `Proliferatelink`, `Rangeling`, `Deworded`, `Thoughtweft`, `Blurry`, `BedtimeStory`,
//!    `Aggressive`, `JustASecond`, `BestInShow`, `Negamorph`, `Coststorm`, `Motivate`, `Shackle`,
//!    `Annihinfect`, `GrazingType`, `Planet`, `LandCasualty`, `Reflect`, `Forbidden`, `Megalegendary`).
//! 3. Co-op Boss/Event token primitives (`CardType::Boss`, `CardType::Event`,
//!    `ControllerFilter::{ChallengeDeck, ChallengeHeroes}`, `ControllerSelector::{ChallengeDeck, ChallengeHeroes}`,
//!    `DamageTriggerRecipient::{ChallengeDeck, ChallengeHeroes}`).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::{KeywordAbility, ProtectionClause, ProtectionFromQuality},
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageRecipient,
    effects::{DecisionReply, SeedCard},
    face_down::FaceUpAbility,
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    land::LandType,
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{BorderColor, CardType, PrintingMetadata, Program, ProgramKind},
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::PromptChoiceReply,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Archer",
        "Bear",
        "Beeble",
        "Cow",
        "Cyborg",
        "Dinosaur",
        "Eldrazi",
        "Elemental",
        "Employee",
        "Goblin",
        "Horror",
        "Human",
        "Insect",
        "Kithkin",
        "Knight",
        "Merfolk",
        "Monk",
        "Ninja",
        "Phyrexian",
        "Pirate",
        "Plant",
        "Soldier",
        "Turtle",
        "Wrestler",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-lane2-test".into(), [0u8; 32], members).expect("vocab"),
    )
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

fn compile_with_layout(
    vocab: &CreatureTypeVocabulary,
    layout: &str,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = make_card(
        layout,
        name,
        vec![face(name, type_line, mana_cost, pt, oracle_text)],
    );
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn compile_normal(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    compile_with_layout(vocab, "normal", name, type_line, mana_cost, pt, oracle_text)
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    start_game_n_at(vocab, vec![ALICE, BOB], cards, mana, step)
}

fn start_game_n_at(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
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
        "stage2-lane2-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-lane2-v1".into(),
        "stage2-lane2-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let first = seats[0];
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            seats,
            first,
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

fn try_reply(game: &GameState, choice: DecisionReply) -> bool {
    let pending = game.pending_decision().expect("expected pending decision");
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor: pending.chooser(),
        command: GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    })
    .is_ok()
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

fn advance_until_decision(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if game.pending_decision().is_some() {
            return game;
        }
        game = pass(&game);
    }
    panic!("never reached pending decision; at {:?}", game.turn());
}

fn advance_to_step(mut game: GameState, target: Step) -> GameState {
    for _ in 0..100 {
        if game.turn().expect("turn").position().step == target && game.pending_decision().is_none()
        {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
                    continue;
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    game = reply(&game, DecisionReply::DeclareBlockers(vec![]));
                    continue;
                }
                _ => panic!(
                    "unexpected decision while advancing to {target:?}: {:?}",
                    pending.frame()
                ),
            }
        }
        game = pass(&game);
    }
    panic!("did not reach step {target:?}; stuck at {:?}", game.turn());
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

fn with_haste(mut p: Program) -> Program {
    p.printed_keywords.insert(KeywordAbility::Haste);
    p
}

fn plain_creature(vocab: &CreatureTypeVocabulary, name: &str, p: &str, t: &str) -> Program {
    compile_normal(
        vocab,
        name,
        "Creature — Human",
        Some("{1}"),
        Some((p, t)),
        "",
    )
}

fn bf(owner: SeatId) -> ObjectDestination {
    ObjectDestination::Battlefield { controller: owner }
}

fn declare_single_attacker(game: GameState, attacker: ObjectId, defender: SeatId) -> GameState {
    let game = advance_until_decision(game);
    reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker,
            defender,
            defending_planeswalker: None,
        }]),
    )
}

// ============================================================================
// 1. PROTECTION QUALITIES (7 cards)
// ============================================================================

#[test]
fn protection_word_count_black_border_watermark_collector_parity_and_die_rolls_block_legality() {
    let vocab = test_vocab();

    let knight_two_words = compile_normal(
        &vocab,
        "Knight of the Kitchen Sink",
        "Artifact Creature — Cyborg Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "First strike, protection from two-word names (Nothing with exactly two words in its name can block, target, deal damage to, or attach to this creature. Hyphenated words are one word.)",
    );
    assert!(
        knight_two_words
            .printed_keywords
            .contains(&KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Clause(ProtectionClause {
                    word_count_in_name: 2,
                    flags: ProtectionClause::FLAG_WORD_COUNT_IN_NAME,
                    ..ProtectionClause::default()
                })
            ))
    );

    let knight_black = compile_normal(
        &vocab,
        "Knight of the Kitchen Sink",
        "Artifact Creature — Cyborg Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "First strike, protection from black borders",
    );
    let knight_watermark = compile_normal(
        &vocab,
        "Knight of the Kitchen Sink",
        "Artifact Creature — Cyborg Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "First strike, protection from watermarks",
    );
    let knight_even = compile_normal(
        &vocab,
        "Knight of the Kitchen Sink",
        "Artifact Creature — Cyborg Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "First strike, protection from even collector numbers",
    );
    let knight_odd = compile_normal(
        &vocab,
        "Knight of the Kitchen Sink",
        "Artifact Creature — Cyborg Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "First strike, protection from odd collector numbers",
    );
    let _lab_attire = compile_normal(
        &vocab,
        "Proper Laboratory Attire",
        "Artifact — Equipment",
        Some("{1}"),
        None,
        "Equipped creature gets +2/+1 and has protection from die rolls.\nEquip {2}",
    );

    // Hyphenated two-word name ("Soul-Scar Mage") cannot block protection from two-word names;
    // one-word name ("Bear") can block.
    let mut game = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(knight_two_words),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: plain_creature(&vocab, "Soul-Scar Mage", "2", "2"),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: bf(BOB),
                program: plain_creature(&vocab, "Bear", "2", "2"),
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let atk = object(&game, 1).id();
    let blk_two = object(&game, 2).id();
    let blk_one = object(&game, 3).id();
    game = declare_single_attacker(game, atk, BOB);
    game = advance_until_decision(game);
    assert!(
        !try_reply(
            &game,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: blk_two,
                attacker: atk,
            }])
        ),
        "two-word hyphenated creature 'Soul-Scar Mage' must be blocked by protection from two-word names"
    );
    assert!(
        try_reply(
            &game,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: blk_one,
                attacker: atk,
            }])
        ),
        "one-word creature 'Bear' must be allowed to block"
    );

    // Black borders, watermarks, even/odd collector numbers:
    let mut black_wm_even = plain_creature(&vocab, "BlackEven", "2", "2");
    black_wm_even.printing_metadata = Some(Box::new(PrintingMetadata {
        artist: Some("Quinton Hoover".to_owned()),
        watermark: Some("Orzhov".to_owned()),
        border_color: Some(BorderColor::Black),
        collector_number: Some("42a".to_owned()),
        art_figure_count: Some(1),
        ..PrintingMetadata::default()
    }));
    let mut silver_odd = plain_creature(&vocab, "SilverOdd", "2", "2");
    silver_odd.printing_metadata = Some(Box::new(PrintingMetadata {
        artist: Some("Mark Tedin".to_owned()),
        watermark: None,
        border_color: Some(BorderColor::Silver),
        collector_number: Some("41".to_owned()),
        art_figure_count: Some(2),
        ..PrintingMetadata::default()
    }));

    for (knight_prog, label, black_blocked, silver_blocked) in [
        (knight_black, "black borders", true, false),
        (knight_watermark, "watermarks", true, false),
        (knight_even, "even collector numbers", true, false),
        (knight_odd, "odd collector numbers", false, true),
    ] {
        let mut g = start_game_at(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: bf(ALICE),
                    program: with_haste(knight_prog),
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: bf(BOB),
                    program: black_wm_even.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: bf(BOB),
                    program: silver_odd.clone(),
                },
            ],
            &[],
            Step::DeclareAttackers,
        );
        let a = object(&g, 1).id();
        let b_even = object(&g, 2).id();
        let b_odd = object(&g, 3).id();
        g = declare_single_attacker(g, a, BOB);
        g = advance_until_decision(g);
        let can_even = try_reply(
            &g,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_even,
                attacker: a,
            }]),
        );
        assert_eq!(!can_even, black_blocked, "case {label} vs black_wm_even");
        let can_odd = try_reply(
            &g,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_odd,
                attacker: a,
            }]),
        );
        assert_eq!(!can_odd, silver_blocked, "case {label} vs silver_odd");
    }

    // Protection from die rolls:
    let die_roller = compile_normal(
        &vocab,
        "Die Roller",
        "Creature — Human",
        Some("{1}"),
        Some(("2", "2")),
        "When this creature enters, roll a six-sided die.",
    );
    assert!(die_roller.contains_die_roll());
    let non_roller = plain_creature(&vocab, "Normal Bear", "2", "2");
    assert!(!non_roller.contains_die_roll());
    let mut prot_die_creature = plain_creature(&vocab, "Protected", "2", "2");
    prot_die_creature
        .printed_keywords
        .insert(KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_DIE_ROLLS,
                ..ProtectionClause::default()
            }),
        ));
    let mut g = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(prot_die_creature),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: die_roller,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: bf(BOB),
                program: non_roller,
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let a = object(&g, 1).id();
    let b_die = object(&g, 2).id();
    let b_norm = object(&g, 3).id();
    g = declare_single_attacker(g, a, BOB);
    g = advance_until_decision(g);
    assert!(
        !try_reply(
            &g,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_die,
                attacker: a,
            }])
        ),
        "creature that rolls a die must not block creature with protection from die rolls"
    );
    assert!(
        try_reply(
            &g,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_norm,
                attacker: a,
            }])
        ),
        "normal creature must be able to block creature with protection from die rolls"
    );
}

#[test]
fn fascist_art_director_artist_choice_and_protection() {
    let vocab = test_vocab();
    let director = compile_normal(
        &vocab,
        "Fascist Art Director",
        "Creature — Human Horror",
        Some("{1}{W}{W}"),
        Some(("2", "2")),
        "{W}{W}: This creature gains protection from the artist of your choice until end of turn.",
    );
    let ab_id = director.activated[0].id;
    let mut by_beard = plain_creature(&vocab, "Beard Creature", "2", "2");
    by_beard.printing_metadata = Some(Box::new(PrintingMetadata {
        artist: Some("Edward P. Beard, Jr.".to_owned()),
        ..PrintingMetadata::default()
    }));
    let mut by_tedin = plain_creature(&vocab, "Tedin Creature", "2", "2");
    by_tedin.printing_metadata = Some(Box::new(PrintingMetadata {
        artist: Some("Mark Tedin".to_owned()),
        ..PrintingMetadata::default()
    }));

    let mut game = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(director),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: by_beard,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: bf(BOB),
                program: by_tedin,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
        Step::PrecombatMain,
    );
    let dir_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: dir_id,
            ability: ab_id,
            payment: pay_mana(&[(ManaType::White, 2)]),
        },
    )
    .into_state();
    // Pass both players to resolve the activated ability; it must pause for Artist PromptChoice.
    game = advance_until_decision(game);
    assert!(matches!(
        game.pending_decision().expect("artist prompt").frame(),
        RuleFrame::PromptChoice(_)
    ));
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Artist("Edward P. Beard, Jr.".to_owned())),
    );

    let b_beard = object(&game, 2).id();
    let b_tedin = object(&game, 3).id();
    game = declare_single_attacker(game, dir_id, BOB);
    game = advance_until_decision(game);
    assert!(
        !try_reply(
            &game,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_beard,
                attacker: dir_id,
            }])
        ),
        "creature by chosen artist must not block Fascist Art Director"
    );
    assert!(
        try_reply(
            &game,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_tedin,
                attacker: dir_id,
            }])
        ),
        "creature by different artist must be allowed to block"
    );
}

// ============================================================================
// 2. PLAYTEST & UN-SET KEYWORDS
// ============================================================================

#[test]
fn nimble_art_menace_and_thoughtweft_behavior() {
    let vocab = test_vocab();
    let brigid = compile_normal(
        &vocab,
        "Brigid, Who's Seen Some Stuff",
        "Legendary Creature — Kithkin Archer",
        Some("{2}{W}"),
        Some(("2", "3")),
        "Vigilance\nNimble (This creature can't be blocked by creatures with power 3 or greater.)\nKithkin you control have thoughtweft.",
    );
    let kithkin_flyer = compile_normal(
        &vocab,
        "Kithkin Flyer",
        "Creature — Kithkin",
        Some("{1}{W}"),
        Some(("1", "1")),
        "Flying",
    );

    let game = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: brigid,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: bf(ALICE),
                program: kithkin_flyer,
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let eval = game.execution().evaluated_characteristics().unwrap();
    let brigid_id = object(&game, 1).id();
    let kf_id = object(&game, 2).id();
    assert!(
        eval.get(brigid_id)
            .unwrap()
            .has_keyword(KeywordAbility::Flying)
    );
    assert!(
        eval.get(kf_id)
            .unwrap()
            .has_keyword(KeywordAbility::Vigilance)
    );
    assert!(eval.get(kf_id).unwrap().has_keyword(KeywordAbility::Nimble));

    // Nimble check:
    let mut nimble_only = plain_creature(&vocab, "Nimble Runner", "2", "2");
    nimble_only.printed_keywords.insert(KeywordAbility::Nimble);
    let mut g2 = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(nimble_only),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: plain_creature(&vocab, "Big", "3", "3"),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: bf(BOB),
                program: plain_creature(&vocab, "Small", "2", "2"),
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let a = object(&g2, 1).id();
    let b_big = object(&g2, 2).id();
    let b_small = object(&g2, 3).id();
    g2 = declare_single_attacker(g2, a, BOB);
    g2 = advance_until_decision(g2);
    assert!(
        !try_reply(
            &g2,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_big,
                attacker: a,
            }])
        ),
        "power 3 creature must not block Nimble attacker"
    );
    assert!(
        try_reply(
            &g2,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_small,
                attacker: a,
            }])
        ),
        "power 2 creature must be allowed to block Nimble attacker"
    );

    // Art menace check:
    let _garbage = compile_normal(
        &vocab,
        "Garbage Elemental",
        "Creature — Elemental",
        Some("{4}{R}"),
        Some(("3", "3")),
        "Unleash\nEach creature you control with any kind of counter on it has art menace.",
    );
    let mut art_menace_atk = plain_creature(&vocab, "Art Attacker", "2", "2");
    art_menace_atk
        .printed_keywords
        .insert(KeywordAbility::ArtMenace);
    let mut one_fig = plain_creature(&vocab, "Solo", "2", "2");
    one_fig.printing_metadata = Some(Box::new(PrintingMetadata {
        art_figure_count: Some(1),
        ..PrintingMetadata::default()
    }));
    let mut two_fig = plain_creature(&vocab, "Duo", "2", "2");
    two_fig.printing_metadata = Some(Box::new(PrintingMetadata {
        art_figure_count: Some(2),
        ..PrintingMetadata::default()
    }));
    let mut g3 = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(art_menace_atk),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: one_fig,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: bf(BOB),
                program: two_fig,
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let a3 = object(&g3, 1).id();
    let b1 = object(&g3, 2).id();
    let b2 = object(&g3, 3).id();
    g3 = declare_single_attacker(g3, a3, BOB);
    g3 = advance_until_decision(g3);
    assert!(!try_reply(
        &g3,
        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
            blocker: b1,
            attacker: a3,
        }])
    ));
    assert!(try_reply(
        &g3,
        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
            blocker: b2,
            attacker: a3,
        }])
    ));
}

#[test]
fn rangeling_deworded_bedtime_story_and_deck_metadata() {
    let vocab = test_vocab();
    let nearby = compile_normal(
        &vocab,
        "Nearby Planet",
        "Land",
        None,
        None,
        "Rangeling\nThis land enters tapped.\nWhen this land enters, sacrifice it unless you pay {1}.",
    );
    let muraganda = compile_normal(
        &vocab,
        "Muraganda Eldrazi",
        "Creature — Eldrazi Dinosaur",
        Some("{5}"),
        Some(("5", "5")),
        "Devoid\nDeworded",
    );
    let forbidden = compile_normal(
        &vocab,
        "Can't Quite Recall",
        "Instant",
        Some("{U}"),
        None,
        "Forbidden\nTarget player draws three cards.",
    );
    assert!(forbidden.forbidden_in_starting_deck);

    let saga = compile_normal(
        &vocab,
        "Night of the Flying Merfolk",
        "Enchantment — Saga",
        Some("{2}{U}"),
        None,
        "Bedtime story\nI — Create two 1/1 blue Merfolk creature tokens.\nII — Put a flying counter on each tapped creature you control.\nIII — Draw a card for each creature you control that dealt combat damage to a player this turn.",
    );

    let mut game = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: nearby,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: bf(ALICE),
                program: muraganda,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: bf(ALICE),
                program: saga,
            },
        ],
        &[],
        Step::PrecombatMain,
    );
    let eval = game.execution().evaluated_characteristics().unwrap();
    let planet_view = eval.get(object(&game, 1).id()).unwrap();
    for lt in LandType::ALL {
        assert!(
            planet_view.current_land_subtypes.contains(&lt),
            "Rangeling must grant land type {lt:?}"
        );
    }
    let eldrazi_view = eval.get(object(&game, 2).id()).unwrap();
    assert!(
        eldrazi_view.has_no_abilities(),
        "Deworded creature must report has_no_abilities() == true"
    );

    // Bedtime story: 0 lore counters on entry and at PrecombatMain; gains 1 at Step::End!
    let saga_id = object(&game, 3).id();
    assert_eq!(
        game.execution()
            .lore_counters()
            .get(&saga_id)
            .cloned()
            .unwrap_or_else(|| 0.into()),
        0.into()
    );
    game = advance_to_step(game, Step::End);
    assert_eq!(
        game.execution()
            .lore_counters()
            .get(&saga_id)
            .cloned()
            .unwrap_or_else(|| 0.into()),
        1.into(),
        "Bedtime story Saga must gain its lore counter at the beginning of controller's end step"
    );
}

#[test]
fn tantrum_blocker_assigns_excess_damage_to_attacking_player() {
    let vocab = test_vocab();
    let _toddlers_rage = compile_normal(
        &vocab,
        "Toddler's Rage",
        "Enchantment — Aura",
        Some("{R}"),
        None,
        "Flash\nEnchant creature\nEnchanted creature gets +2/+1 and has tantrum.",
    );
    let mut tantrum_blocker = plain_creature(&vocab, "Tantrum Giant", "5", "5");
    tantrum_blocker
        .printed_keywords
        .insert(KeywordAbility::Tantrum);
    let attacker = plain_creature(&vocab, "Small Attacker", "2", "2");

    let mut game = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(attacker),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: tantrum_blocker,
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let atk_id = object(&game, 1).id();
    let blk_id = object(&game, 2).id();
    game = declare_single_attacker(game, atk_id, BOB);
    game = advance_until_decision(game);
    game = reply(
        &game,
        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
            blocker: blk_id,
            attacker: atk_id,
        }]),
    );
    // Advance to BOB's Tantrum damage assignment (ALICE's 2/2 has only 1 recipient so it auto-assigns)!
    game = advance_until_decision(game);
    game = reply(
        &game,
        DecisionReply::AssignCombatDamage(vec![
            CombatDamageAssignment {
                source: blk_id,
                target: DamageRecipient::Creature(atk_id),
                amount: 2.into(),
            },
            CombatDamageAssignment {
                source: blk_id,
                target: DamageRecipient::Player(ALICE),
                amount: 3.into(),
            },
        ]),
    );
    assert_eq!(
        game.execution().life_total(ALICE),
        Some(&17.into()),
        "Tantrum blocker must deal 3 excess combat damage to attacking player"
    );
}

#[test]
fn alpha_strike_and_art_rampage_combat_behavior() {
    let vocab = test_vocab();
    let janitor = compile_normal(
        &vocab,
        "Jetpack Janitor",
        "Creature — Human Employee",
        Some("{2}{W}"),
        Some(("2", "2")),
        "Alpha strike",
    );
    let _aardwolf = compile_normal(
        &vocab,
        "Aardwolf's Advantage",
        "Sorcery",
        Some("{3}{R}"),
        None,
        "Creatures you control get +2/+0 and gain alpha strike until end of turn.",
    );
    let zombie = plain_creature(&vocab, "Zombie", "2", "2");
    let mut game = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(janitor),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: zombie,
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let atk_id = object(&game, 1).id();
    let blk_id = object(&game, 2).id();
    game = declare_single_attacker(game, atk_id, BOB);
    game = advance_until_decision(game);
    game = reply(
        &game,
        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
            blocker: blk_id,
            attacker: atk_id,
        }]),
    );
    // Jetpack Janitor ("j") comes before Zombie ("z"), so Jetpack Janitor gets first strike
    // and kills Zombie before Zombie deals damage (single recipient auto-assigns)!
    game = advance_to_step(game, Step::EndCombat);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(object(&game, 2).zone(), ObjectZone::Graveyard(BOB));

    let omr = compile_normal(
        &vocab,
        "Our Market Research Shows That Players Like Really Long Card Names So We Made this Card to Have the Absolute Longest Card Name Ever Elemental",
        "Creature — Elemental",
        Some("{1}{G}{G}"),
        Some(("2", "2")),
        "Art rampage 2",
    );
    assert_eq!(omr.triggered.len(), 1);
}

#[test]
fn motivate_shackle_negamorph_coststorm_annihinfect_grazing_planet_land_casualty_reflect_compile() {
    let vocab = test_vocab();

    let lazier = compile_normal(
        &vocab,
        "Lazier Goblin",
        "Creature — Goblin",
        Some("{1}{R}"),
        Some(("3", "3")),
        "Motivate {3}{R}\nWhen Lazier Goblin enters, it deals 2 damage to any target.",
    );
    assert_eq!(lazier.activated.len(), 1);
    assert_eq!(lazier.additional_battlefield_abilities.len(), 1);

    // Behavioral check: Lazier Goblin (with Haste) cannot attack until motivated; after motivating
    // at sorcery speed in PrecombatMain, it CAN attack!
    let motivate_ab_id = lazier.activated[0].id;
    let game_unmotivated = start_game_at(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: bf(ALICE),
            program: with_haste(lazier.clone()),
        }],
        &[],
        Step::DeclareAttackers,
    );
    // Unmotivated creature has no legal attackers, so no DeclareAttackers decision is prompted.
    assert!(
        game_unmotivated.pending_decision().is_none(),
        "unmotivated creature must not be offered as a legal attacker"
    );

    let mut game_motivated = start_game_at(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: bf(ALICE),
            program: with_haste(lazier),
        }],
        &[(ALICE, ManaType::Red, 4)],
        Step::PrecombatMain,
    );
    let gob_id = object(&game_motivated, 1).id();
    game_motivated = advance(
        &game_motivated,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: gob_id,
            ability: motivate_ab_id,
            payment: pay_mana(&[(ManaType::Red, 4)]),
        },
    )
    .into_state();
    // Resolve Motivate activation and advance to DeclareAttackers: now gob_id CAN attack!
    game_motivated = declare_single_attacker(game_motivated, gob_id, BOB);
    assert!(
        game_motivated.execution().combat().is_some(),
        "motivated creature must be able to declare an attack"
    );

    let collar = compile_normal(
        &vocab,
        "Avacyn's Collar, the Symbol of Her Church",
        "Artifact — Equipment",
        Some("{1}"),
        None,
        "Equipped creature can't attack, block, or transform, and its activated abilities can't be activated.\nShackle {3}",
    );
    assert_eq!(collar.activated.len(), 1);

    let flavor = compile_normal(
        &vocab,
        "Flavor Disaster",
        "Enchantment Creature — Elemental Pirate",
        Some("{3}{G}"),
        Some(("3", "4")),
        "Reach\nWhen Flavor Disaster enters the battlefield or when it's turned face up, target creature gets +X/+X until end of turn, where X is Flavor Disaster's power.\nNegamorph {1}{G}",
    );
    assert!(
        flavor
            .face_up_abilities
            .iter()
            .any(|f| matches!(f, FaceUpAbility::Negamorph(_)))
    );

    let friarball = compile_normal(
        &vocab,
        "Friarball",
        "Sorcery",
        Some("{2}{W}"),
        None,
        "Create a 2/2 white Monk creature token.\nCoststorm",
    );
    assert_eq!(friarball.triggered.len(), 1);

    let annihinfect_creature = compile_normal(
        &vocab,
        "Annihinfect Eldrazi",
        "Creature — Phyrexian Eldrazi",
        Some("{8}"),
        Some(("10", "10")),
        "Annihinfect",
    );
    assert_eq!(annihinfect_creature.triggered.len(), 1);

    let cow = compile_normal(
        &vocab,
        "Dairy Cow",
        "Creature — Cow",
        Some("{1}{G}"),
        Some(("1", "3")),
        "Grazing type",
    );
    assert_eq!(cow.entry_counter_abilities.len(), 1);

    let hideout = compile_normal(
        &vocab,
        "Maestros' Totally Safe Hideout",
        "Land",
        None,
        None,
        "Land casualty 2\nMaestros' Totally Safe Hideout enters the battlefield tapped.\n{T}: Add {U}, {B}, or {R}.",
    );
    assert_eq!(hideout.triggered.len(), 1);

    let lotus = compile_normal(
        &vocab,
        "Mirrored Lotus",
        "Artifact",
        Some("{0}"),
        None,
        "Reflect {0}\n{T}, Exile Mirrored Lotus: Add three mana of any one color.",
    );
    assert_eq!(lotus.triggered.len(), 1);

    let bear = compile_normal(
        &vocab,
        "Bear with Set's Mechanic",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Vigilance\nAggressive",
    );
    assert!(bear.printed_keywords.contains(&KeywordAbility::Aggressive));

    let seedling = compile_normal(
        &vocab,
        "Phyrexian Seedling",
        "Creature — Phyrexian Plant",
        Some("{2}{G}"),
        Some(("0", "0")),
        "Phyrexian Seedling enters the battlefield with a +1/+1 counter on it.\nProliferatelink",
    );
    assert!(
        seedling
            .printed_keywords
            .contains(&KeywordAbility::Proliferatelink)
    );
}

// ============================================================================
// 3. CO-OP BOSS & EVENT TOKENS (ttmc)
// ============================================================================

#[test]
fn coop_boss_and_event_tokens_compile_and_validate() {
    let vocab = test_vocab();

    let karai_plan = compile_with_layout(
        &vocab,
        "token",
        "Event: Karai's Planning",
        "Event",
        None,
        None,
        "The heroes lose 3 life and the bosses gain 3 life.",
    );
    assert!(karai_plan.card_types.contains(&CardType::Event));
    assert!(matches!(karai_plan.kind, ProgramKind::Spell(_)));

    let slash_smash = compile_with_layout(
        &vocab,
        "token",
        "Event: Slash's Smash",
        "Event",
        None,
        None,
        "Destroy all Turtles.",
    );
    assert!(slash_smash.card_types.contains(&CardType::Event));
    assert!(matches!(slash_smash.kind, ProgramKind::Spell(_)));

    let shredder_challenge = compile_with_layout(
        &vocab,
        "token",
        "Event: Shredder's Challenge",
        "Event",
        None,
        None,
        "Return two Ninja cards at random from the boss graveyard to the battlefield under the Boss team's control.",
    );
    assert!(shredder_challenge.card_types.contains(&CardType::Event));

    let baxter = compile_with_layout(
        &vocab,
        "token",
        "Event: Baxter's Experiments",
        "Event",
        None,
        None,
        "Copy the next event the bosses play.",
    );
    assert!(baxter.card_types.contains(&CardType::Event));

    let rat_king = compile_with_layout(
        &vocab,
        "token",
        "Rat King, the Chaosbringer",
        "Boss",
        None,
        None,
        "Ninjas the bosses control have deathtouch.",
    );
    assert!(rat_king.card_types.contains(&CardType::Boss));

    let leatherhead = compile_with_layout(
        &vocab,
        "token",
        "Leatherhead, Sewer Gator",
        "Boss",
        None,
        None,
        "When this boss enters, the bosses gain 5 life for each boss in play.",
    );
    assert!(leatherhead.card_types.contains(&CardType::Boss));

    let karai = compile_with_layout(
        &vocab,
        "token",
        "Karai, Shadow Warrior",
        "Boss",
        None,
        None,
        "Whenever a creature the heroes control dies, the heroes lose 1 life.",
    );
    assert!(karai.card_types.contains(&CardType::Boss));

    let shredder = compile_with_layout(
        &vocab,
        "token",
        "Shredder, Foot Clan Overlord",
        "Boss",
        None,
        None,
        "Whenever a creature the bosses control dies, the heroes lose 1 life.",
    );
    assert!(shredder.card_types.contains(&CardType::Boss));

    let chrome_dome = compile_with_layout(
        &vocab,
        "token",
        "Chrome Dome, Cyber-Ninja",
        "Boss",
        None,
        None,
        "Ninjas the bosses control get +1/+0 for each boss in play.",
    );
    assert!(chrome_dome.card_types.contains(&CardType::Boss));

    let slash = compile_with_layout(
        &vocab,
        "token",
        "Slash, the Dark Mirror",
        "Boss",
        None,
        None,
        "Attacking creatures the bosses control have first strike.",
    );
    assert!(slash.card_types.contains(&CardType::Boss));

    let bebop = compile_with_layout(
        &vocab,
        "token",
        "Bebop, Porcine Punk",
        "Boss",
        None,
        None,
        "Whenever the bosses attack, put a +1/+1 counter on each creature named Foot Disciple.",
    );
    assert!(bebop.card_types.contains(&CardType::Boss));
}

// ============================================================================
// 4. FAIL-CLOSED TESTS
// ============================================================================

#[test]
fn unsupported_or_malformed_keyword_parameters_fail_closed() {
    let vocab = test_vocab();
    let bad_perm = make_card(
        "normal",
        "Invalid Artifact Spell",
        vec![face(
            "Invalid Artifact Spell",
            "Artifact",
            Some("{1}"),
            None,
            "Destroy all creatures.",
        )],
    );
    assert!(
        compile_v2_with_reason(&bad_perm, &vocab).is_err(),
        "ordinary permanent with bare spell text must fail closed"
    );

    // JustASecond and BestInShow were implemented in Stage 2 R2 Lane 2 and now compile cleanly.
    let just_a_second = make_card(
        "normal",
        "Just A Second Test",
        vec![face(
            "Just A Second Test",
            "Creature — Insect",
            Some("{1}{G}"),
            Some(("2", "2")),
            "Just a second",
        )],
    );
    assert!(
        compile_v2_with_reason(&just_a_second, &vocab).is_ok(),
        "Just a second must compile cleanly"
    );
    let best_in_show = make_card(
        "normal",
        "Best In Show Test",
        vec![face(
            "Best In Show Test",
            "Creature — Human",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Best in show",
        )],
    );
    assert!(
        compile_v2_with_reason(&best_in_show, &vocab).is_err(),
        "Best in show as a bare printed keyword must remain fail-closed"
    );
}

#[test]
fn megalegendary_planet_blurry_aggressive_and_coststorm_behavior() {
    let vocab = test_vocab();

    // 1. Megalegendary sets Program::max_copies_in_deck() == Some(1).
    let vazal = compile_normal(
        &vocab,
        "Vazal, the Compleat",
        "Legendary Artifact Creature — Phyrexian",
        Some("{5}"),
        Some(("5", "5")),
        "Megalegendary\nVigilance, trample",
    );
    assert_eq!(
        vazal.max_copies_in_deck(),
        Some(1),
        "Megalegendary must report max_copies_in_deck() == Some(1)"
    );

    // 2. Planet compiles with ETB linked-exile trigger.
    let planet = compile_normal(
        &vocab,
        "Test Planet",
        "Enchantment",
        Some("{2}"),
        None,
        "Planet",
    );
    assert_eq!(planet.triggered.len(), 1);

    // 3. Blurry: without glasses, BOB cannot block Blurry Beeble.
    let beeble = compile_normal(
        &vocab,
        "Blurry Beeble",
        "Artifact Creature — Cyborg Beeble",
        Some("{1}{U}"),
        Some(("2", "1")),
        "Blurry\nWhenever this creature deals combat damage to a player, you may draw a card. If you do, discard a card.",
    );
    let mut g_blurry = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(beeble),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: bf(BOB),
                program: plain_creature(&vocab, "No Glasses Blocker", "2", "2"),
            },
        ],
        &[],
        Step::DeclareAttackers,
    );
    let b_atk = object(&g_blurry, 1).id();
    let b_blk = object(&g_blurry, 2).id();
    g_blurry = declare_single_attacker(g_blurry, b_atk, BOB);
    g_blurry = advance_until_decision(g_blurry);
    assert!(
        !try_reply(
            &g_blurry,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: b_blk,
                attacker: b_atk,
            }])
        ),
        "Blurry attacker must not be blockable when defending player is not wearing glasses"
    );

    // 4. Aggressive: creates an additional combat phase where ONLY Aggressive creatures may attack.
    let bear = compile_normal(
        &vocab,
        "Bear with Set's Mechanic",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Vigilance\nAggressive",
    );
    let vanilla = plain_creature(&vocab, "Vanilla Haste", "2", "2");
    let mut g_agg = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(bear),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: bf(ALICE),
                program: with_haste(vanilla),
            },
        ],
        &[],
        Step::PrecombatMain,
    );
    let agg_id = object(&g_agg, 1).id();
    let van_id = object(&g_agg, 2).id();
    // First combat: attack with Aggressive bear (has Vigilance so stays untapped).
    g_agg = declare_single_attacker(g_agg, agg_id, BOB);
    // Advance past EndCombat into the Aggressive additional combat phase's DeclareAttackers on Turn 1!
    g_agg = advance_until_decision(g_agg);
    assert_eq!(
        g_agg.turn().expect("turn").position().number,
        1,
        "Aggressive extra combat phase must occur on the same turn (Turn 1)"
    );
    assert_eq!(
        g_agg.turn().expect("turn").position().step,
        Step::DeclareAttackers,
        "Aggressive must schedule an additional combat phase immediately after the first"
    );
    assert!(
        !try_reply(
            &g_agg,
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: van_id,
                defender: BOB,
                defending_planeswalker: None,
            }])
        ),
        "non-Aggressive creature must not be able to attack during the Aggressive extra combat phase"
    );
    assert!(
        try_reply(
            &g_agg,
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: agg_id,
                defender: BOB,
                defending_planeswalker: None,
            }])
        ),
        "Aggressive creature must be able to attack during the Aggressive extra combat phase"
    );

    // 5. Coststorm: playing a land (MV 0) + casting two MV-1 spells yields 2 distinct MVs -> 2 copies + 1 original = 3 Monk tokens.
    let friarball = compile_normal(
        &vocab,
        "Friarball",
        "Sorcery",
        Some("{2}{W}"),
        None,
        "Create a 2/2 white Monk creature token.\nCoststorm",
    );
    let plains = compile_normal(&vocab, "Plains", "Basic Land — Plains", None, None, "");
    let mv1_a = compile_normal(
        &vocab,
        "Cantrip A",
        "Sorcery",
        Some("{W}"),
        None,
        "You gain 1 life.",
    );
    let mv1_b = compile_normal(
        &vocab,
        "Cantrip B",
        "Sorcery",
        Some("{W}"),
        None,
        "You gain 1 life.",
    );
    let mut g_cs = start_game_at(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: plains,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv1_a,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv1_b,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: friarball,
            },
        ],
        &[(ALICE, ManaType::White, 5)],
        Step::PrecombatMain,
    );
    let land_id = object(&g_cs, 1).id();
    g_cs = advance(&g_cs, ALICE, GameCommand::PlayLand { land: land_id }).into_state();
    let c2 = object(&g_cs, 2).id();
    g_cs = advance(
        &g_cs,
        ALICE,
        GameCommand::CastUntargeted {
            spell: c2,
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    g_cs = pass(&g_cs);
    g_cs = pass(&g_cs);
    let c3 = object(&g_cs, 3).id();
    g_cs = advance(
        &g_cs,
        ALICE,
        GameCommand::CastUntargeted {
            spell: c3,
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    g_cs = pass(&g_cs);
    g_cs = pass(&g_cs);
    let c4 = object(&g_cs, 4).id();
    g_cs = advance(
        &g_cs,
        ALICE,
        GameCommand::CastUntargeted {
            spell: c4,
            payment: pay_mana(&[(ManaType::White, 3)]),
        },
    )
    .into_state();
    // Resolve Coststorm trigger + 2 copies + original Friarball.
    for _ in 0..10 {
        if g_cs.execution().window().entries().is_empty() {
            break;
        }
        g_cs = pass(&g_cs);
    }
    let monk_count = g_cs
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.is_token && o.is_creature())
        .count();
    assert_eq!(
        monk_count, 3,
        "Coststorm with prior MV {{0, 1, 1}} must create 2 copies + 1 original = 3 Monk tokens"
    );
}
