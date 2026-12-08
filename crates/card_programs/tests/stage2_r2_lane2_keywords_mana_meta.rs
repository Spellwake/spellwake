//! Behavioral and fail-closed tests for Stage 2 Round 2 Lane 2:
//! Remaining Keywords, Enchant/Mana/Supertype & Contraption/Player-Mutation Primitives.

use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_engine::{
    activated::ExtraActivationCost,
    attachment::{AttachmentKind, EnchantRestriction, EnchantZoneKind},
    characteristics::KeywordAbility,
    mana::ManaType,
    program::{ControllerFilter, EntryCounterAbility, ProgramKind, Supertype},
};

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Artifact",
        "Athlete",
        "Bear",
        "Bird",
        "Brushwagg",
        "Cat",
        "Centaur",
        "Child",
        "Chimera",
        "Cleric",
        "Construct",
        "Dog",
        "Elemental",
        "Elf",
        "Goblin",
        "Human",
        "Insect",
        "Lobster",
        "Ninja",
        "Noble",
        "Orc",
        "Performer",
        "Rabbit",
        "Scientist",
        "Slug",
        "Soldier",
        "Spirit",
        "Spy",
        "Vampire",
        "Waiter",
        "Warrior",
        "Wizard",
        "Wolf",
        "Wrestler",
        "Wurm",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(CreatureTypeVocabulary::new(members).expect("valid vocabulary"))
}

fn make_card(
    name: &str,
    mana_cost: &str,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> InventoryCard {
    InventoryCard {
        id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_owned()),
        type_line: type_line.to_owned(),
        oracle_text: Some(oracle_text.to_owned()),
        power: pt.map(|(p, _)| p.to_owned()),
        toughness: pt.map(|(_, t)| t.to_owned()),
        loyalty: None,
        defense: None,
        color_indicator: None,
        card_faces: Vec::new(),
        legalities: Default::default(),
        set: "tst".to_owned(),
        set_type: "funny".to_owned(),
        collector_number: "1".to_owned(),
        rarity: "rare".to_owned(),
        artist: Some("Test Artist".to_owned()),
        watermark: Some("league".to_owned()),
        border_color: Some("silver".to_owned()),
        attraction_lights: Vec::new(),
        all_parts: Vec::new(),
    }
}

#[test]
fn supertype_host_lowers_and_validates() {
    let vocab = test_vocab();
    let labro = make_card(
        "Labro Bot",
        "{5}",
        "Host Artifact Creature — Dog",
        "When this creature enters, return target host card or card with augment from your graveyard to your hand.",
        Some(("3", "3")),
    );
    let prog = compile_v2_with_reason(&labro, &vocab).expect("Labro Bot should compile");
    prog.validate(&vocab).expect("Labro Bot should validate");
    assert!(prog.supertypes.contains(&Supertype::Host));

    let success = make_card(
        "Success!",
        "{W}",
        "Instant",
        "Target creature gets +2/+2 until end of turn. If it's a host or has augment, it gains lifelink until end of turn.",
        None,
    );
    let prog = compile_v2_with_reason(&success, &vocab).expect("Success! should compile");
    prog.validate(&vocab).expect("Success! should validate");
}

#[test]
fn non_static_keywords_ingest_augment_best_in_show_compile() {
    let vocab = test_vocab();
    let teachers_pet = make_card(
        "Teacher's Pet",
        "{1}{W}",
        "Creature — Cat Bird Scientist",
        "{2}{W}, Sacrifice this creature: Search your library for a card with augment, combine it with target host you control, then shuffle.",
        Some(("1", "2")),
    );
    let prog = compile_v2_with_reason(&teachers_pet, &vocab).expect("Teacher's Pet should compile");
    prog.validate(&vocab)
        .expect("Teacher's Pet should validate");

    let oddric = make_card(
        "Oddric, Lunar Marquis",
        "{2}{B}",
        "Legendary Creature — Human Soldier",
        "At the beginning of each combat, creatures you control gain banding until end of turn if a creature you control has banding. The same is true for changeling, devoid, fear, flanking, horsemanship, ingest, intimidate, landwalk, shroud, tantrum, wither, and the activated ability \"Sacrifice this creature: Add {C}.\"",
        Some(("3", "3")),
    );
    let prog = compile_v2_with_reason(&oddric, &vocab).expect("Oddric should compile");
    prog.validate(&vocab).expect("Oddric should validate");
}

#[test]
fn enchant_zone_any_zone_and_multiple_lower_faithfully() {
    let vocab = test_vocab();

    let zone_of_flame = make_card(
        "Zone of Flame",
        "{4}{R}{R}{R}",
        "Enchantment — Aura",
        "Enchant zone\nWhenever one or more cards enter or leave enchanted zone, Zone of Flame deals 1 damage to each opponent.",
        None,
    );
    let prog =
        compile_v2_with_reason(&zone_of_flame, &vocab).expect("Zone of Flame should compile");
    prog.validate(&vocab)
        .expect("Zone of Flame should validate");
    let ProgramKind::Permanent(def) = &prog.kind else {
        panic!("expected permanent");
    };
    assert_eq!(
        def.attachment,
        Some(AttachmentKind::Aura(EnchantRestriction::AnyZone))
    );

    let soulmates = make_card(
        "Soulmates",
        "{2}{G}",
        "Enchantment — Aura",
        "Enchant two creatures\nEnchanted creatures each get +1/+1 and have hexproof.\nWhen one of the enchanted creatures dies, destroy the other.",
        None,
    );
    let prog = compile_v2_with_reason(&soulmates, &vocab).expect("Soulmates should compile");
    prog.validate(&vocab).expect("Soulmates should validate");
    let ProgramKind::Permanent(def) = &prog.kind else {
        panic!("expected permanent");
    };
    assert!(matches!(
        def.attachment,
        Some(AttachmentKind::Aura(EnchantRestriction::Multiple {
            count: 2,
            ..
        }))
    ));

    let anim_lib = make_card(
        "Animate Library",
        "{4}{U}{U}",
        "Enchantment — Aura",
        "Enchant your library",
        None,
    );
    let prog =
        compile_v2_with_reason(&anim_lib, &vocab).expect("Animate Library enchant should compile");
    let ProgramKind::Permanent(def) = &prog.kind else {
        panic!("expected permanent");
    };
    assert_eq!(
        def.attachment,
        Some(AttachmentKind::Aura(EnchantRestriction::Zone {
            zone: EnchantZoneKind::Library,
            owner: ControllerFilter::You,
        }))
    );
}

#[test]
fn meta_special_mana_symbols_lower_and_unknown_fails_closed() {
    let vocab = test_vocab();

    let little_girl = make_card(
        "Little Girl",
        "{HW}",
        "Creature — Human Child",
        "",
        Some(("1", "1")),
    );
    let prog = compile_v2_with_reason(&little_girl, &vocab).expect("Little Girl should compile");
    prog.validate(&vocab).expect("Little Girl should validate");
    assert!(prog.extra_cast_costs.iter().any(|c| matches!(
        c,
        ExtraActivationCost::PayHalfMana {
            mana_type: ManaType::White,
            ..
        }
    )));

    let keeper = make_card(
        "Keeper of the Crown",
        "{2}{L}",
        "Creature — Human Noble",
        "Other legendary creatures you control get +1/+1 and have indestructible.",
        Some(("2", "2")),
    );
    let prog = compile_v2_with_reason(&keeper, &vocab).expect("Keeper of the Crown should compile");
    prog.validate(&vocab).expect("Keeper should validate");
    assert!(
        prog.extra_cast_costs
            .iter()
            .any(|c| matches!(c, ExtraActivationCost::PayLegendaryMana(_)))
    );

    let boulder_jockey = make_card(
        "Boulder Jockey",
        "{2}{R}{D}",
        "Creature — Goblin",
        "",
        Some(("2", "2")),
    );
    let prog = compile_v2_with_reason(&boulder_jockey, &vocab)
        .expect("Boulder Jockey cost should compile");
    assert!(
        prog.extra_cast_costs
            .iter()
            .any(|c| matches!(c, ExtraActivationCost::PayLandDrop(_)))
    );

    // Fail-closed: unknown mana symbol `{Q}` must still be rejected.
    let bad = make_card(
        "Bad Mana",
        "{1}{Q}",
        "Creature — Goblin",
        "",
        Some(("1", "1")),
    );
    assert_eq!(
        compile_v2_with_reason(&bad, &vocab),
        Err(LoweringError::InvalidMetadata(
            "v2:meta:unknown-mana-symbol"
        ))
    );
}

#[test]
fn half_mana_and_infinite_mana_bundles_compile() {
    let vocab = test_vocab();

    let waiters = make_card(
        "Mons's Goblin Waiters",
        "{R}",
        "Creature — Goblin Waiter",
        "Sacrifice a creature or land: Add {HR}.",
        Some(("1", "1")),
    );
    let prog = compile_v2_with_reason(&waiters, &vocab).expect("Waiters should compile");
    prog.validate(&vocab).expect("Waiters should validate");

    let mox_lotus = make_card(
        "Mox Lotus",
        "{15}",
        "Artifact",
        "{T}: Add {∞}.\n{100}: Add one mana of any color.",
        None,
    );
    let prog = compile_v2_with_reason(&mox_lotus, &vocab).expect("Mox Lotus should compile");
    prog.validate(&vocab).expect("Mox Lotus should validate");
}

#[test]
fn mana_spend_rules_and_wave3_player_object_mutations_compile() {
    let vocab = test_vocab();

    for (name, mana, ty, text, pt) in [
        (
            "Secret Base",
            "",
            "Land",
            "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a spell that shares a watermark with this land.",
            None,
        ),
        (
            "Underdome",
            "",
            "Land",
            "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to pay Un-costs.",
            None,
        ),
        (
            "Watermarket",
            "",
            "Land",
            "{T}: Add {C}{C}. Spend this mana only to cast spells with watermarks.",
            None,
        ),
        (
            "Sole Performer",
            "{2}{G}{G}",
            "Creature — Elf Performer",
            "{T}: Add {T}{T}. Activate only once each turn.",
            Some(("3", "3")),
        ),
        (
            "Transcantation",
            "{1}{R}",
            "Instant",
            "Target instant or sorcery spell becomes a copy of Lightning Bolt. Its controller may choose new targets for it.",
            None,
        ),
        (
            "You're in Command",
            "{1}{W}",
            "Sorcery",
            "Choose target creature you own and control. That creature becomes your commander. Any other commanders you have are no longer your commander.",
            None,
        ),
        (
            "Log Flume",
            "",
            "Artifact — Attraction",
            "Visit — Choose up to four creatures you control. Those creatures jump in a log until end of turn.",
            None,
        ),
        (
            "Brushstroke Paintermage",
            "{3}{U}",
            "Creature — Human Wizard",
            "{T}: Target permanent's artist becomes the artist of your choice until end of turn.",
            Some(("2", "2")),
        ),
        (
            "Clocknapper",
            "{3}{U}{U}",
            "Creature — Human Spy",
            "When this creature enters, choose beginning phase, first main phase, combat phase, postcombat main phase, or ending phase. Steal that phase from target player during their next turn.",
            Some(("2", "2")),
        ),
    ] {
        let card = make_card(name, mana, ty, text, pt);
        let prog = compile_v2_with_reason(&card, &vocab)
            .unwrap_or_else(|e| panic!("{name} failed to compile: {e:?}"));
        prog.validate(&vocab)
            .unwrap_or_else(|e| panic!("{name} failed to validate: {e:?}"));
    }
}

#[test]
fn remaining_25_keywords_lower_faithfully() {
    let vocab = test_vocab();

    let spaceship = make_card(
        "Vuzzle Spaceship",
        "{4}{R}{R}",
        "Artifact Creature — Construct",
        "Spaceship 6",
        Some(("0", "0")),
    );
    let prog = compile_v2_with_reason(&spaceship, &vocab).expect("Spaceship should compile");
    prog.validate(&vocab).expect("Spaceship should validate");
    assert!(
        prog.printed_keywords
            .contains(&KeywordAbility::Spaceship(6))
    );
    assert!(prog.entry_counter_abilities.iter().any(|e| matches!(
        e,
        EntryCounterAbility::FixedPlusOne(n) if *n == 6.into()
    )));

    let lifening = make_card(
        "Lifening Elemental",
        "{5}{B}",
        "Creature — Vampire Elemental",
        "Lifelink\nSplice onto instant or sorcery {1}{B}",
        Some(("5", "5")),
    );
    let prog =
        compile_v2_with_reason(&lifening, &vocab).expect("Lifening Elemental should compile");
    prog.validate(&vocab)
        .expect("Lifening Elemental should validate");
    assert!(prog.splice.is_some());

    let arcanum = make_card(
        "Arcanum Things",
        "{1}{W}",
        "Artifact — Equipment",
        "Equipped creature has flying.\nEquip {2}\nEquipment swap {2}{W}",
        None,
    );
    let prog = compile_v2_with_reason(&arcanum, &vocab).expect("Arcanum Things should compile");
    prog.validate(&vocab)
        .expect("Arcanum Things should validate");
    assert!(
        prog.printed_keywords
            .contains(&KeywordAbility::EquipmentSwap)
    );

    let boltfire = make_card(
        "Boltfire",
        "{R}",
        "Sorcery",
        "Boltfire deals 2 damage to any target.\nFlashforward {4}{R}",
        None,
    );
    let prog = compile_v2_with_reason(&boltfire, &vocab).expect("Boltfire should compile");
    prog.validate(&vocab).expect("Boltfire should validate");
    assert!(prog.flashforward_cost.is_some());

    let weaponized = make_card(
        "Weaponized Scrap",
        "{4}",
        "Artifact Creature — Construct",
        "Upgrade",
        Some(("4", "4")),
    );
    let prog =
        compile_v2_with_reason(&weaponized, &vocab).expect("Weaponized Scrap should compile");
    assert!(prog.printed_keywords.contains(&KeywordAbility::Upgrade));
    assert!(prog.printed_keywords.contains(&KeywordAbility::Haste));

    let shinobi = make_card(
        "Panglacial Shinobi",
        "{2}{U}",
        "Creature — Wurm Ninja",
        "Library ninjutsu {1}{U}\nWhenever Panglacial Shinobi deals combat damage to a player, draw a card.",
        Some(("3", "3")),
    );
    let prog = compile_v2_with_reason(&shinobi, &vocab).expect("Panglacial Shinobi should compile");
    prog.validate(&vocab)
        .expect("Panglacial Shinobi should validate");
    assert!(
        prog.printed_keywords
            .contains(&KeywordAbility::LibraryNinjutsu)
    );

    // Keep CatalogFace imported for any future multi-face tests.
    let _ = std::any::type_name::<CatalogFace>();
}
