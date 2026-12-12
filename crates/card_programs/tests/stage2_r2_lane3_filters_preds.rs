//! Stage 2 Round 2 Lane 3 behavioral and fail-closed tests:
//! - `PrintingFilter` & `ExtendedPrintingMetadata` (`Border`, `HasWatermark`, `Rarity`,
//!   `Premium`, `IsWordy`, `HasReminderText`, `HasFlavorText`, `FlavorTextLinesCount`,
//!   `HasHalfFraction`, `HasArtTag`, `HasHat`, `HasLegsAtLeast`, `FacingInArt`,
//!   `ArtistNamed`/`ArtistChosen`/`SharesArtistInGroup`, `DoesNotShareArtWithControlledPermanent`,
//!   `CollectorNumberMatchesChosenValue`, `MostLinesInTextBox`, `LowestCollectorNumber`,
//!   `RulesTextRefersTo`, `BannedOrRestrictedConstructed`, `InWinningDeckOfEvent`).
//! - `AnyOfFilters` disjunction with `merge_clauses` preservation (`Park Re-Entry`).
//! - `SharedObjectProperty::Artist` (`Artful Looter`).
//! - `ExtraObjectFlags` (`IS_COMBINED`, `NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN`).
//! - `NameRuleFilter::LetterCountCompareSource` (`Stone-Cold Basilisk`).
//! - `PlayerSelector::TeamMembersOf`, `ResolvingPlayer::PersonOutsideTheGame`,
//!   `PlayerSelector::TabletopUnGamePlayers` (`Get a Life`, `Defective Detective`, `Side Quest`).
//! - Strict black-border isolation (`v2:honor-system:black-border-forbidden`) for all Tabletop
//!   Honor System physical/attire/cross-game/external-person predicates and player refs.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{
    RulesInteger,
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::SeedCard,
    game::{GameContext, GameId, GameState},
    mana::{FloatingMana, ManaType},
    object_identity::{CardId, ObjectDestination},
    priority::SeatId,
    program::{
        ArtFacingDirection, BorderColor, CardBorderFilter, CardRarity, ExtendedPrintingMetadata,
        PrintingFilter, PrintingMetadata, Program, RarityMask,
    },
    setup::GameSeed,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Advisor",
        "Artificer",
        "Assassin",
        "Bard",
        "Basilisk",
        "Bear",
        "Beast",
        "Beeble",
        "Cat",
        "Clamfolk",
        "Clown",
        "Contraption",
        "Cyborg",
        "Dragon",
        "Elemental",
        "Elf",
        "Employee",
        "Gamer",
        "Goblin",
        "Hatificer",
        "Hero",
        "Horse",
        "Human",
        "Knight",
        "Lizard",
        "Pegasus",
        "Performer",
        "Rat",
        "Rebel",
        "Robot",
        "Rogue",
        "Shaman",
        "Soldier",
        "Spy",
        "Squirrel",
        "Troll",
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
        CreatureTypeVocabulary::new("stage2-r2-lane3-test".into(), [0u8; 32], members)
            .expect("vocab"),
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

fn make_un_card(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("un-{name}"),
        oracle_id: Some(format!("oracle-un-{name}")),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![face(name, type_line, mana_cost, pt, oracle_text)],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test-un",
    }
}

fn make_black_border_card(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> InventoryCard {
    let mut card = make_un_card(name, type_line, mana_cost, pt, oracle_text);
    card.required_by_base_formats = true;
    card
}

fn plain_creature(vocab: &CreatureTypeVocabulary, name: &str, p: &str, t: &str) -> Program {
    let card = make_black_border_card(name, "Creature — Human", Some("{1}{W}"), Some((p, t)), "");
    compile_v2_with_reason(&card, vocab).expect("plain creature compiles")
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
        "stage2-r2-lane3-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-r2-lane3-v1".into(),
        "stage2-r2-lane3-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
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
    );
    GameState::initialize_scheduled(
        GameId(1),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
}

#[test]
fn printing_filter_static_metadata_matches_orthogonally() {
    let vocab = test_vocab();

    let mut black_prog = plain_creature(&vocab, "Black Card", "2", "2");
    black_prog.printing_metadata = Some(Box::new(PrintingMetadata {
        artist: Some("Mark Tedin".to_owned()),
        watermark: Some("Goblin Explosioneers".to_owned()),
        border_color: Some(BorderColor::Black),
        collector_number: Some("10".to_owned()),
        art_figure_count: Some(1),
        ..PrintingMetadata::default()
    }));
    black_prog.extended_printing_metadata = Some(Box::new(ExtendedPrintingMetadata {
        is_acorn: true,
        rarity: Some(CardRarity::Rare),
        is_foil: true,
        has_flavor_text: true,
        flavor_text_lines: 2,
        rules_text_lines: 4,
        has_reminder_text: true,
        has_half_fraction: true,
        art_tags: BTreeSet::from(["hat".to_owned(), "squirrel".to_owned(), "hot".to_owned()]),
        art_facing: Some(ArtFacingDirection::Left),
        art_leg_count: Some(4),
        rules_text: Some("Whenever an artifact or Contraption enters, draw a card.".to_owned()),
        banned_or_restricted_constructed: true,
        winning_event_tags: BTreeSet::from(["Mythic Championship".to_owned()]),
        ..ExtendedPrintingMetadata::default()
    }));

    let mut plain_prog = plain_creature(&vocab, "Plain Card", "2", "2");
    plain_prog.printing_metadata = Some(Box::new(PrintingMetadata {
        artist: Some("Rebecca Guay".to_owned()),
        watermark: None,
        border_color: Some(BorderColor::White),
        collector_number: Some("99".to_owned()),
        art_figure_count: Some(1),
        ..PrintingMetadata::default()
    }));
    plain_prog.extended_printing_metadata = Some(Box::new(ExtendedPrintingMetadata {
        rarity: Some(CardRarity::Common),
        rules_text_lines: 2,
        art_facing: Some(ArtFacingDirection::Right),
        art_leg_count: Some(2),
        rules_text: Some("Draw a card.".to_owned()),
        ..ExtendedPrintingMetadata::default()
    }));

    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::Border(CardBorderFilter::Black)),
        Some(true)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::Border(
            CardBorderFilter::SilverOrAcorn
        )),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::Border(
            CardBorderFilter::SilverOrAcorn
        )),
        Some(false)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::Border(CardBorderFilter::White)),
        Some(true)
    );

    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::HasAnyWatermark),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::HasAnyWatermark),
        Some(false)
    );

    let rare_or_mythic = RarityMask::RARE.union(RarityMask::MYTHIC_RARE);
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::Rarity(rare_or_mythic)),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::Rarity(rare_or_mythic)),
        Some(false)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::Premium),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::Premium),
        Some(false)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::IsWordy),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::IsWordy),
        Some(false)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::HasReminderText(true)),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::HasReminderText(false)),
        Some(true)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::HasFlavorText(true)),
        Some(true)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::FlavorTextLinesExact(2)),
        Some(true)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::HasHalfFraction),
        Some(true)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::HasHat { negated: false }),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::HasHat { negated: false }),
        Some(false)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::HasLegsAtLeast(4)),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::HasLegsAtLeast(4)),
        Some(false)
    );
    assert_eq!(
        black_prog
            .matches_static_printing_filter(PrintingFilter::FacingInArt(ArtFacingDirection::Left)),
        Some(true)
    );
    assert_eq!(
        plain_prog
            .matches_static_printing_filter(PrintingFilter::FacingInArt(ArtFacingDirection::Left)),
        Some(false)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::BannedOrRestrictedConstructed),
        Some(true)
    );
    assert_eq!(
        black_prog.matches_static_printing_filter(PrintingFilter::RulesTextRefersTo {
            any_types: spellwake_engine::program::CardTypeMask::ARTIFACT,
            artifact_subtype: None,
        }),
        Some(true)
    );
    assert_eq!(
        plain_prog.matches_static_printing_filter(PrintingFilter::RulesTextRefersTo {
            any_types: spellwake_engine::program::CardTypeMask::ARTIFACT,
            artifact_subtype: None,
        }),
        Some(false)
    );
}

#[test]
fn super_secret_tech_and_goblin_haberdasher_static_selectors_evaluate_faithfully() {
    let vocab = test_vocab();

    let sst = compile_v2_with_reason(
        &make_un_card(
            "Super Secret Tech",
            "Artifact",
            Some("{3}"),
            None,
            "Premium spells cost {1} less to cast.\nPremium creatures get +1/+1.",
        ),
        &vocab,
    )
    .expect("Super Secret Tech compiles");

    let haberdasher = compile_v2_with_reason(
        &make_un_card(
            "Goblin Haberdasher",
            "Creature — Goblin Hatificer",
            Some("{2}{R}"),
            Some(("2", "2")),
            "Menace\nOther creatures you control wearing hats in their art have menace.",
        ),
        &vocab,
    )
    .expect("Goblin Haberdasher compiles");

    let mut foil_hat = plain_creature(&vocab, "Foil Hatter", "2", "2");
    foil_hat.extended_printing_metadata = Some(Box::new(ExtendedPrintingMetadata {
        is_foil: true,
        art_tags: BTreeSet::from(["hat".to_owned()]),
        ..ExtendedPrintingMetadata::default()
    }));

    let nonfoil_no_hat = plain_creature(&vocab, "Plain Bear", "2", "2");

    let seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: sst,
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: haberdasher,
        },
        SeedCard {
            card: CardId(3),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: foil_hat,
        },
        SeedCard {
            card: CardId(4),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: nonfoil_no_hat,
        },
    ];

    let game = start_game(vocab, seeds, &[]);
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");

    let foil_view = eval
        .objects
        .values()
        .find(|o| o.current_names.iter().any(|n| n.as_str() == "Foil Hatter"))
        .expect("Foil Hatter on battlefield");
    let plain_view = eval
        .objects
        .values()
        .find(|o| o.current_names.iter().any(|n| n.as_str() == "Plain Bear"))
        .expect("Plain Bear on battlefield");

    // Super Secret Tech pumps foil creature to 3/3, leaves nonfoil at 2/2.
    assert_eq!(
        foil_view.power_toughness.as_ref().unwrap().derived.power,
        RulesInteger::from(3)
    );
    assert_eq!(
        plain_view.power_toughness.as_ref().unwrap().derived.power,
        RulesInteger::from(2)
    );

    // Goblin Haberdasher grants Menace to hat-wearing creature, not to plain bear.
    assert!(foil_view.keywords.contains(&KeywordAbility::Menace));
    assert!(!plain_view.keywords.contains(&KeywordAbility::Menace));
}

#[test]
fn first_come_first_served_lowest_collector_number_compiles_and_validates() {
    let vocab = test_vocab();

    let fcfs = compile_v2_with_reason(
        &make_un_card(
            "First Come, First Served",
            "Enchantment",
            Some("{1}{W}"),
            None,
            "Each attacking or blocking creature with the lowest collector number among attacking or blocking creatures has first strike.",
        ),
        &vocab,
    )
    .expect("First Come, First Served compiles");

    let mut low_cn = plain_creature(&vocab, "Early Card", "2", "2");
    low_cn.printing_metadata = Some(Box::new(PrintingMetadata {
        collector_number: Some("12a".to_owned()),
        ..PrintingMetadata::default()
    }));
    let mut high_cn = plain_creature(&vocab, "Late Card", "2", "2");
    high_cn.printing_metadata = Some(Box::new(PrintingMetadata {
        collector_number: Some("140".to_owned()),
        ..PrintingMetadata::default()
    }));

    assert!(fcfs.validate(&vocab).is_ok());
    assert_eq!(
        low_cn
            .printing_metadata
            .as_deref()
            .and_then(PrintingMetadata::collector_number_value),
        Some(12)
    );
    assert_eq!(
        high_cn
            .printing_metadata
            .as_deref()
            .and_then(PrintingMetadata::collector_number_value),
        Some(140)
    );
}

#[test]
fn wave5_wave3_filters_and_player_refs_compile_and_validate() {
    let vocab = test_vocab();

    let cards = [
        make_un_card(
            "Rare-B-Gone",
            "Sorcery",
            Some("{2}{B}{R}"),
            None,
            "Each player sacrifices all permanents that are rare or mythic rare, then each player reveals their hand and discards all cards that are rare or mythic rare.",
        ),
        make_un_card(
            "Park Re-Entry",
            "Sorcery",
            Some("{3}{W}"),
            None,
            "Return up to two target creature cards that each have a hat and/or mana value 3 or less from your graveyard to the battlefield.",
        ),
        make_un_card(
            "Kindly Cognician",
            "Artifact Creature — Cyborg Artificer",
            Some("{4}"),
            Some(("2", "3")),
            "Spells you cast that refer to artifacts or Contraptions in their rules text cost {1} less to cast.",
        ),
        make_un_card(
            "Artful Looter",
            "Creature — Human Wizard",
            Some("{1}{U}"),
            Some(("1", "1")),
            "{T}: Draw a card, then discard a card.\nWhenever a permanent that shares an artist with another permanent you control enters, untap this creature.",
        ),
        make_un_card(
            "Ordinary Pony",
            "Host Creature — Horse",
            Some("{2}{W}"),
            Some(("2", "3")),
            "When this creature enters, you may exile target non-Horse creature you control that wasn't put onto the battlefield with this ability this turn, then return it to the battlefield under its owner's control.",
        ),
        make_un_card(
            "Duh",
            "Instant",
            Some("{B}"),
            None,
            "Destroy target creature with reminder text.",
        ),
        make_un_card(
            "Old Guard",
            "Artifact Creature — Cyborg Soldier",
            Some("{1}{W}"),
            Some(("2", "2")),
            "{W}, {T}: Tap target creature without reminder text.",
        ),
        make_un_card(
            "Park Map",
            "Artifact",
            Some("{1}"),
            None,
            "{1}, Sacrifice this artifact: Search your library for a land card that doesn't have the same art as a permanent you control, reveal it, put it into your hand, then shuffle.",
        ),
        make_un_card(
            "Get a Life",
            "Instant",
            Some("{W}"),
            None,
            "Target player and each of that player's teammates exchange life totals.",
        ),
        make_un_card(
            "Defective Detective",
            "Creature — Human Spy",
            Some("{1}{U}"),
            Some(("1", "2")),
            "This creature can't be blocked.\nWhen this creature enters, a person outside the game looks at target opponent's hand and chooses a card from it. That player reveals that card.",
        ),
        make_un_card(
            "Side Quest",
            "Sorcery",
            Some("{3}{U}"),
            None,
            "Target player in an Un-game you can see from your seat gains control of target creature you control until your next turn. At the beginning of your next upkeep, put two +1/+1 counters on that creature.",
        ),
        make_un_card(
            "Pointy Finger of Doom",
            "Artifact",
            Some("{4}"),
            None,
            "{3}, {T}: Spin this artifact in the middle of the table so that it rotates completely at least once, then destroy the closest permanent the finger points to.",
        ),
    ];

    for card in &cards {
        let prog = compile_v2_with_reason(card, &vocab)
            .unwrap_or_else(|e| panic!("{} should compile, got: {:?}", card.name, e));
        prog.validate(&vocab)
            .unwrap_or_else(|e| panic!("{} failed validate: {:?}", card.name, e));
    }
}

#[test]
fn black_border_cards_fail_closed_on_tabletop_honor_system_predicates_and_player_refs() {
    let vocab = test_vocab();

    let forbidden_on_black_border = [
        make_black_border_card(
            "BB Ladies Knight",
            "Creature — Human Knight",
            Some("{3}{W}"),
            Some(("2", "2")),
            "Flying\nSpells cast by players wearing at least one item of women's clothing cost {1} less to cast.",
        ),
        make_black_border_card(
            "BB Prismatic Wardrobe",
            "Sorcery",
            Some("{2}{W}"),
            None,
            "Destroy target nonartifact, nonland permanent that doesn't share a color with clothing worn by its controller.",
        ),
        make_black_border_card(
            "BB Ass Whuppin",
            "Sorcery",
            Some("{1}{W}{B}"),
            None,
            "Destroy target silver-bordered or acorn permanent in any game you can see from your seat.",
        ),
        make_black_border_card(
            "BB Bar Entry",
            "Instant",
            Some("{2}{W}"),
            None,
            "Destroy target creature with any part of its head higher than the bar.",
        ),
        make_black_border_card(
            "BB Defective Detective",
            "Creature — Human Spy",
            Some("{1}{U}"),
            Some(("1", "2")),
            "When this creature enters, a person outside the game looks at target opponent's hand and chooses a card from it. That player reveals that card.",
        ),
        make_black_border_card(
            "BB Side Quest",
            "Sorcery",
            Some("{3}{U}"),
            None,
            "Target player in an Un-game you can see from your seat gains control of target creature you control until your next turn.",
        ),
        make_black_border_card(
            "BB Pointy Finger",
            "Artifact",
            Some("{4}"),
            None,
            "{3}, {T}: Spin this artifact in the middle of the table so that it rotates completely at least once, then destroy the closest permanent the finger points to.",
        ),
    ];

    for card in &forbidden_on_black_border {
        let err = compile_v2_with_reason(card, &vocab)
            .expect_err(&format!("{} MUST fail closed on black-border", card.name));
        assert_eq!(
            err.reason_code(),
            "v2:honor-system:black-border-forbidden",
            "{} must reject with black-border-forbidden, got {:?}",
            card.name,
            err
        );
    }
}

#[test]
fn prismatic_wardrobe_and_ladies_knight_un_cards_compile_and_validate() {
    let vocab = test_vocab();

    let wardrobe = compile_v2_with_reason(
        &make_un_card(
            "Prismatic Wardrobe",
            "Sorcery",
            Some("{2}{W}"),
            None,
            "Destroy target nonartifact, nonland permanent that doesn't share a color with clothing worn by its controller.",
        ),
        &vocab,
    )
    .expect("Prismatic Wardrobe compiles");
    assert!(wardrobe.validate(&vocab).is_ok());

    let ladies_knight = compile_v2_with_reason(
        &make_un_card(
            "Ladies' Knight",
            "Creature — Human Knight",
            Some("{3}{W}"),
            Some(("2", "2")),
            "Flying\nSpells cast by players wearing at least one item of women's clothing cost {1} less to cast.",
        ),
        &vocab,
    )
    .expect("Ladies' Knight compiles");
    assert!(ladies_knight.validate(&vocab).is_ok());

    let white_creature = plain_creature(&vocab, "White Knight", "2", "2");

    let seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: wardrobe,
        },
        SeedCard {
            card: CardId(2),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: white_creature,
        },
    ];

    let game = start_game(vocab, seeds, &[(ALICE, ManaType::White, 3)]);
    assert!(game.execution().evaluated_characteristics().is_ok());
}

#[test]
fn stone_cold_basilisk_letter_count_ignores_punctuation_and_spaces() {
    let name_a = ObjectNames::single(EnglishCardName::new("Stone-Cold Basilisk".into()).unwrap());
    let name_b = ObjectNames::single(EnglishCardName::new("A-B C!D?".into()).unwrap());
    assert_eq!(
        spellwake_engine::program::count_letters_in_names(&name_a),
        17
    );
    assert_eq!(
        spellwake_engine::program::count_letters_in_names(&name_b),
        4
    );
}
