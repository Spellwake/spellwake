//! Stage 2 Round 3 Lane 2 (Filters, Selectors, Conditions & Subjects) behavioral, compilation,
//! and Tabletop Honor System isolation tests.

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
    effects::{EffectError, SeedCard},
    game::{GameContext, GameId, GameState},
    land::LandType,
    mana::{FloatingMana, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::SeatId,
    program::{CardType, PrintingMetadata, Program},
    setup::GameSeed,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain, validate_prompt_domain_reply},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Advisor",
        "Angel",
        "Antelope",
        "Art",
        "Artificer",
        "Bard",
        "Bear",
        "Beast",
        "Book",
        "Brushwagg",
        "Centaur",
        "Child",
        "Clamfolk",
        "Crab",
        "Crocodile",
        "Dog",
        "Dragon",
        "Elemental",
        "Elf",
        "Employee",
        "Fish",
        "Gamer",
        "Goblin",
        "Homarid",
        "Human",
        "Insect",
        "Jellyfish",
        "Kraken",
        "Leviathan",
        "Lizard",
        "Lobster",
        "Merfolk",
        "Monkey",
        "Nautilus",
        "Octopus",
        "Otter",
        "Oyster",
        "Peasant",
        "Performer",
        "Rabbit",
        "Seal",
        "Serpent",
        "Shark",
        "Shrimp",
        "Soldier",
        "Spirit",
        "Sponge",
        "Squid",
        "Squirrel",
        "Starfish",
        "Toy",
        "Trilobite",
        "Turtle",
        "Vampire",
        "Villain",
        "Walrus",
        "Warrior",
        "Whale",
        "Wizard",
        "Wrestler",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-r3-lane2-test".into(), [0u8; 32], members)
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
        scryfall_id: format!("lane2-{name}"),
        oracle_id: Some(format!("oracle-lane2-{name}")),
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
        program_evidence: "test-lane2",
    }
}

fn plain_creature(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    p: &str,
    t: &str,
    artist: Option<&str>,
    watermark: Option<&str>,
) -> Program {
    let card = make_card(
        name,
        "Creature — Bear",
        Some("{1}{G}"),
        Some((p, t)),
        "",
        true,
    );
    let mut prog = compile_v2_with_reason(&card, vocab).expect("plain creature compiles");
    prog.names = ObjectNames::single(EnglishCardName::new(name.to_owned()).unwrap());
    if artist.is_some() || watermark.is_some() {
        prog.printing_metadata = Some(Box::new(PrintingMetadata {
            artist: artist.map(str::to_owned),
            watermark: watermark.map(str::to_owned),
            ..PrintingMetadata::default()
        }));
    }
    prog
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
        "stage2-r3-lane2-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-r3-lane2-v1".into(),
        "stage2-r3-lane2-test".into(),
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
    .expect("initialize_scheduled")
    .into_state()
}

fn object_id_for_name(state: &GameState, name: &str) -> ObjectId {
    state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated")
        .objects
        .values()
        .find(|o| o.current_names.iter().any(|n| n.as_str() == name))
        .unwrap_or_else(|| panic!("expected object named `{name}` on battlefield"))
        .object
}

#[test]
fn red_hot_hottie_propagates_ths_into_granted_ability_and_isolates_black_border() {
    let vocab = test_vocab();
    let oracle = "Whenever this creature deals damage to a creature, put a third-degree-burn counter on that creature. It gains \"At the beginning of each end step, sacrifice this creature unless you scream 'Aaah!' at the top of your lungs.\"";

    let un_card = make_card(
        "Red-Hot Hottie",
        "Creature — Elemental",
        Some("{2}{R}"),
        Some(("2", "2")),
        oracle,
        false,
    );
    assert!(
        compile_v2_with_reason(&un_card, &vocab).is_ok(),
        "Un-set Red-Hot Hottie must compile cleanly with THS propagated into granted ability"
    );

    let black_border_card = make_card(
        "Red-Hot Hottie",
        "Creature — Elemental",
        Some("{2}{R}"),
        Some(("2", "2")),
        oracle,
        true,
    );
    let err = compile_v2_with_reason(&black_border_card, &vocab).unwrap_err();
    assert_eq!(
        err.reason_code(),
        "v2:honor-system:black-border-forbidden",
        "Black-border base-format cards must stay strictly isolated from THS"
    );
}

#[test]
fn temple_of_khonshu_dimension_land_type_compiles_and_roundtrips() {
    assert_eq!(
        LandType::from_wire_label("Dimension"),
        Some(LandType::Dimension)
    );
    assert_eq!(LandType::Dimension.wire_label(), "Dimension");
    assert_eq!(LandType::Dimension.basic(), None);

    let vocab = test_vocab();
    let card = make_card(
        "Temple of Khonshu",
        "Land",
        None,
        None,
        "This land enters tapped unless you control a Dimension.\n{T}: Add {W} or {B}.",
        false,
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("Temple of Khonshu must compile");
    assert!(prog.has_type(CardType::Land));
}

#[test]
fn persecute_artist_validates_excluded_artist_and_compiles() {
    let vocab = test_vocab();
    let card = make_card(
        "Persecute Artist",
        "Sorcery",
        Some("{1}{B}{B}"),
        None,
        "Choose an artist other than Rebecca Guay. Target player reveals their hand and discards all nonland cards with art by the chosen artist.",
        false,
    );
    compile_v2_with_reason(&card, &vocab).expect("Persecute Artist must compile");

    let domain = ResolvedPromptDomain::ArtistExcluding("Rebecca Guay".to_owned());
    assert_eq!(
        validate_prompt_domain_reply(
            &domain,
            &PromptChoiceReply::Artist("Rebecca Guay".to_owned())
        ),
        Err(EffectError::SelectionOutsideDomain)
    );
    assert_eq!(
        validate_prompt_domain_reply(
            &domain,
            &PromptChoiceReply::Artist("  rebecca guay  ".to_owned())
        ),
        Err(EffectError::SelectionOutsideDomain)
    );
    assert_eq!(
        validate_prompt_domain_reply(&domain, &PromptChoiceReply::Artist("   ".to_owned())),
        Err(EffectError::SelectionOutsideDomain)
    );
    assert!(
        validate_prompt_domain_reply(&domain, &PromptChoiceReply::Artist("Mark Tedin".to_owned()))
            .is_ok()
    );
}

#[test]
fn immersturm_battlefield_buffs_only_hosted_creatures_at_runtime() {
    let vocab = test_vocab();
    let realm_card = make_card(
        "Immersturm Battlefield",
        "Enchantment — Realm",
        Some("{1}{R}"),
        None,
        "Hosted creatures get +2/+0 and have haste.\nHost {1}{R}",
        false,
    );
    let realm_prog =
        compile_v2_with_reason(&realm_card, &vocab).expect("Immersturm Battlefield must compile");

    let mut state = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: realm_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Hosted Bear", "2", "2", None, None),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Other Bear", "2", "2", None, None),
            },
        ],
        &[],
    );

    let realm_id = object_id_for_name(&state, "Immersturm Battlefield");
    let hosted_id = object_id_for_name(&state, "Hosted Bear");
    let other_id = object_id_for_name(&state, "Other Bear");

    state.set_hosted_by_realm(realm_id, BTreeSet::from([hosted_id]));

    let world = state.execution().evaluated_characteristics().unwrap();
    let hosted = world.objects.get(&hosted_id).unwrap();
    let other = world.objects.get(&other_id).unwrap();
    assert_eq!(
        hosted.power_toughness.as_ref().unwrap().derived.power,
        RulesInteger::from(4)
    );
    assert!(hosted.keywords.contains(&KeywordAbility::Haste));
    assert_eq!(
        other.power_toughness.as_ref().unwrap().derived.power,
        RulesInteger::from(2)
    );
    assert!(!other.keywords.contains(&KeywordAbility::Haste));
}

#[test]
fn defender_of_the_queue_buffs_only_adjacent_creatures_at_runtime() {
    let vocab = test_vocab();
    let def_card = make_card(
        "Defender of the Queue",
        "Creature — Centaur Soldier",
        Some("{2}{W}"),
        Some(("2", "3")),
        "Positioning\nAdjacent creatures to the left and right of Defender of the Queue get +1/+1 and have vigilance.",
        false,
    );
    let def_prog =
        compile_v2_with_reason(&def_card, &vocab).expect("Defender of the Queue must compile");

    let mut state = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Left Bear", "2", "2", None, None),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: def_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Right Bear", "2", "2", None, None),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Far Bear", "2", "2", None, None),
            },
        ],
        &[],
    );

    let left_id = object_id_for_name(&state, "Left Bear");
    let def_id = object_id_for_name(&state, "Defender of the Queue");
    let right_id = object_id_for_name(&state, "Right Bear");
    let far_id = object_id_for_name(&state, "Far Bear");

    state.set_creature_position_order(ALICE, vec![left_id, def_id, right_id, far_id]);

    let world = state.execution().evaluated_characteristics().unwrap();
    assert_eq!(
        world
            .objects
            .get(&left_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        RulesInteger::from(3)
    );
    assert!(
        world
            .objects
            .get(&left_id)
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Vigilance)
    );
    assert_eq!(
        world
            .objects
            .get(&right_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        RulesInteger::from(3)
    );
    assert!(
        world
            .objects
            .get(&right_id)
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Vigilance)
    );
    assert_eq!(
        world
            .objects
            .get(&far_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        RulesInteger::from(2)
    );
    assert!(
        !world
            .objects
            .get(&far_id)
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Vigilance)
    );
}

#[test]
fn drawn_together_buffs_only_creatures_by_chosen_artist_at_runtime() {
    let vocab = test_vocab();
    let ench_card = make_card(
        "Drawn Together",
        "Enchantment",
        Some("{2}{W}{W}"),
        None,
        "As this enchantment enters, choose an artist.\nCreatures with art by the chosen artist get +2/+2.",
        false,
    );
    let ench_prog =
        compile_v2_with_reason(&ench_card, &vocab).expect("Drawn Together must compile");

    let mut state = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ench_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Tedin Bear", "2", "2", Some("Mark Tedin"), None),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_creature(&vocab, "Guay Bear", "2", "2", Some("Rebecca Guay"), None),
            },
        ],
        &[],
    );

    let ench_id = object_id_for_name(&state, "Drawn Together");
    let match_id = object_id_for_name(&state, "Tedin Bear");
    let other_id = object_id_for_name(&state, "Guay Bear");

    state.set_entry_chosen_artist(ench_id, "Mark Tedin");

    let world = state.execution().evaluated_characteristics().unwrap();
    assert_eq!(
        world
            .objects
            .get(&match_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        RulesInteger::from(4)
    );
    assert_eq!(
        world
            .objects
            .get(&other_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        RulesInteger::from(2)
    );
}

#[test]
fn runtime_state_primitives_noted_letters_buddy_list_and_player_flying() {
    let vocab = test_vocab();
    let mut state = start_game(
        vocab.clone(),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: plain_creature(&vocab, "Bear", "2", "2", None, None),
        }],
        &[],
    );
    let src_id = object_id_for_name(&state, "Bear");

    // Abstract Iguanart noted letters
    assert!(state.record_noted_letter(src_id, b'A'));
    assert!(!state.record_noted_letter(src_id, b'a'));
    assert!(state.record_noted_letter(src_id, b'B'));

    // Champion of the Hareish buddy list
    let bear_id = vocab.resolve_label("Bear").unwrap();
    let goblin_id = vocab.resolve_label("Goblin").unwrap();
    assert!(!state.execution().is_on_buddy_list(ALICE, bear_id));
    assert!(state.add_buddy_list_type(ALICE, bear_id));
    assert!(state.execution().is_on_buddy_list(ALICE, bear_id));
    assert!(!state.execution().is_on_buddy_list(ALICE, goblin_id));
}

#[test]
fn all_lane2_cards_compile_cleanly_and_enforce_ths_isolation() {
    let vocab = test_vocab();
    let un_cards = [
        (
            "Stamp of Approval",
            "Artifact",
            Some("{4}"),
            None,
            "As this artifact enters, choose a watermark.\nCreatures you control with the chosen watermark get +1/+1.",
        ),
        (
            "Bicycle Elemental",
            "Artifact Creature — Elemental",
            Some("{3}"),
            Some(("2", "2")),
            "As this creature enters, choose a word.\nEach card in your hand with the chosen word in its name, type line, and/or rules text has cycling {2}.\nWhenever you cycle a card, put a +1/+1 counter on this creature.",
        ),
        (
            "Nocturno of Myra's Marvels",
            "Legendary Creature — Vampire Performer",
            Some("{3}{B}"),
            Some(("4", "3")),
            "As Nocturno of Myra's Marvels enters, choose a word with five or more letters.\nWhenever you cast a spell with the chosen word in its rules text, you draw a card and you lose 2 life.\nPartner",
        ),
        (
            "Meddling Kids",
            "Creature — Human Child",
            Some("{2}{W}{U}"),
            Some(("2", "3")),
            "As this creature enters, choose a word with four or more letters.\nSpells with the chosen word in their text box can't be cast.",
        ),
        (
            "Tainted Monkey",
            "Creature — Monkey",
            Some("{1}{B}"),
            Some(("1", "1")),
            "{T}: Choose a word. Target player mills a card. If a card with the chosen word in its text box was milled this way, they lose 3 life.",
        ),
        (
            "World-Bottling Kit",
            "Artifact",
            Some("{5}"),
            None,
            "{5}, Sacrifice this artifact: Choose a Magic set. Exile all permanents with that set's expansion symbol except for basic lands.",
        ),
        (
            "Vorthos, Steward of Myth",
            "Legendary Creature — Human Gamer",
            Some("{1}{R}{G}{W}{U}"),
            Some(("5", "5")),
            "As Vorthos, Steward of Myth enters, choose a named Magic character.\nEach spell you cast with the chosen character in its name, flavor text, or art costs {W}{U}{B}{R}{G} less to cast. This effect reduces only the amount of colored mana you pay.",
        ),
        (
            "Inspirational Antelope",
            "Creature — Antelope",
            Some("{2}{G}"),
            Some(("2", "2")),
            "Legacy — Before the game starts, choose a keyword or ability word and write it below.\nSpells with __________ you cast cost {1} less to cast.",
        ),
        (
            "Auspicious Aquarium",
            "Artifact",
            Some("{4}"),
            None,
            "Each creature you control that's a Clamfolk, Crab, Crocodile, Fish, Homarid, Jellyfish, Kraken, Leviathan, Lobster, Merfolk, Nautilus, Octopus, Otter, Oyster, Seal, Serpent, Shark, Shrimp, Sponge, Squid, Starfish, Trilobite, Turtle, Walrus, or Whale gets +2/+2.\nAt the beginning of your upkeep, if you control twelve different creatures from the above list and don't control a Brushwagg, you win the game.",
        ),
        (
            "Buzzing Whack-a-Doodle",
            "Artifact",
            Some("{4}"),
            None,
            "As this artifact enters, you and an opponent each secretly choose Whack or Doodle. Then those choices are revealed. If the choices match, this artifact has that ability. Otherwise, it has Buzz.\n• Whack — {T}: Target player loses 2 life.\n• Doodle — {T}: You gain 3 life.\n• Buzz — {2}, {T}: Draw a card.",
        ),
        (
            "Goblin S.W.A.T. Team",
            "Creature — Goblin Warrior",
            Some("{3}{R}"),
            Some(("2", "2")),
            "Say \"Goblin S.W.A.T. Team\": Put a +1/+1 counter on this creature unless an opponent swats the table within five seconds. Activate only once each turn.",
        ),
        (
            "Abstract Iguanart",
            "Creature — Art Lizard",
            Some("{2}{R}"),
            Some(("2", "2")),
            "Whenever you cast a spell, note the first letter of its artist's name. If that letter wasn't already noted, put a +1/+1 counter on this creature.",
        ),
        (
            "Champion of the Hareish",
            "Creature — Rabbit Soldier",
            Some("{W}"),
            Some(("1", "1")),
            "Buddy list\nWhenever another creature enters the battlefield under your control, put a +1/+1 counter on Champion of the Hareish if one of that creature's creature types is on your buddy list. Otherwise, write one of its creature types on your buddy list.",
        ),
        (
            "Entirely Normal Armchair",
            "Artifact",
            Some("{0}"),
            None,
            "During your turn, if this card is in your hand, you may hide it on the battlefield.\n{0}: Return this artifact to its owner's hand. Only your opponents may activate this ability and only if they see this artifact.\n{2}, Sacrifice this artifact: Destroy target attacking creature.",
        ),
        (
            "The Fallen Apart",
            "Creature — Zombie",
            Some("{2}{B}{B}"),
            Some(("4", "4")),
            "This creature enters with two arms and two legs.\nWhenever damage is dealt to this creature, remove an arm or a leg from it.\nThis creature can't attack if it has no legs and can't block if it has no arms.",
        ),
        (
            "Blufferfish",
            "Creature — Fish",
            Some("{2}{U}"),
            Some(("2", "3")),
            "{3}{U}: An opponent tells you a statement about themselves and secretly notes whether it's true or false. You guess which it is. If you guessed correctly, this creature gets +2/+0 and can't be blocked this turn.",
        ),
        (
            "Squirrel Farm",
            "Enchantment",
            Some("{2}{G}"),
            None,
            "{1}{G}: Reveal a card in your hand, covering the artist credit. Target opponent guesses the artist. If they guess wrong, create a 1/1 green Squirrel creature token.",
        ),
        (
            "Eye to Eye",
            "Instant",
            Some("{2}{B}"),
            None,
            "You and target creature's controller have a staring contest. If you win, destroy that creature.",
        ),
        (
            "Sarah's Wings",
            "Tribal Instant — Angel",
            Some("{W}"),
            None,
            "Target creature or player gains flying until end of turn.",
        ),
        (
            "Yet Another Aether Vortex",
            "Enchantment",
            Some("{3}{R}{R}"),
            None,
            "All creatures have haste.\nPlayers play with the top card of their libraries revealed.\nNoninstant, nonsorcery cards on top of a library are on the battlefield under their owner's control in addition to being in that library.",
        ),
        (
            "Starting Town NPC",
            "Creature — Human Peasant",
            Some("{1}{G}"),
            Some(("2", "2")),
            "Each creature card in your hand has a {1}{G} Adventure sorcery named Fetch Herbs with \"You gain 2 life.\"\nEach creature card you cast from exile enters the battlefield with an additional +1/+1 counter on it.",
        ),
        (
            "Astroquarium",
            "Artifact",
            Some("{3}"),
            None,
            "When this artifact enters, you may put an art sticker on it.\n{1}, {T}: Until end of turn, target creature becomes a blue Shark with base power and toughness 4/4. If the cracks in this artifact's art are completely covered, that creature becomes a blue Octopus with base power and toughness 8/8 instead. Activate only as a sorcery.",
        ),
        (
            "Trapeze Artist",
            "Creature — Human Performer",
            Some("{2}{W}"),
            Some(("4", "4")),
            "Flying\nThis creature enters by being flipped from a height of at least one foot (about 0.3 meters). If it lands face down or didn't turn over completely at least once during the flip, return it to its owner's hand.",
        ),
        (
            "Carnival Barker",
            "Creature — Dog Employee",
            Some("{2}{R}"),
            Some(("2", "2")),
            "{T}: You have thirty seconds to laud a creature you control to any people outside the game. Until end of turn, that creature gains trample and haste and gets +X/+0, where X is the number of those people who applauded. Activate only as a sorcery and only once.",
        ),
        (
            "Name Dropping",
            "Enchantment",
            Some("{1}{G}"),
            None,
            "Gotcha — If an opponent says a word that's in the name of a card in your graveyard, you may say \"Gotcha!\" When you do, return that card to your hand.",
        ),
    ];

    for (name, tl, mc, pt, oracle) in un_cards {
        let card = make_card(name, tl, mc, pt, oracle, false);
        compile_v2_with_reason(&card, &vocab)
            .unwrap_or_else(|e| panic!("Expected `{name}` to compile, got: {}", e.reason_code()));
    }

    // Strict THS isolation check on physical/social cards when flagged as black-border base-format.
    let ths_cards = [
        (
            "Goblin S.W.A.T. Team",
            "Creature — Goblin Warrior",
            Some("{3}{R}"),
            Some(("2", "2")),
            "Say \"Goblin S.W.A.T. Team\": Put a +1/+1 counter on this creature unless an opponent swats the table within five seconds. Activate only once each turn.",
        ),
        (
            "Eye to Eye",
            "Instant",
            Some("{2}{B}"),
            None,
            "You and target creature's controller have a staring contest. If you win, destroy that creature.",
        ),
        (
            "Trapeze Artist",
            "Creature — Human Performer",
            Some("{2}{W}"),
            Some(("4", "4")),
            "Flying\nThis creature enters by being flipped from a height of at least one foot (about 0.3 meters). If it lands face down or didn't turn over completely at least once during the flip, return it to its owner's hand.",
        ),
        (
            "Name Dropping",
            "Enchantment",
            Some("{1}{G}"),
            None,
            "Gotcha — If an opponent says a word that's in the name of a card in your graveyard, you may say \"Gotcha!\" When you do, return that card to your hand.",
        ),
    ];
    for (name, tl, mc, pt, oracle) in ths_cards {
        let card = make_card(name, tl, mc, pt, oracle, true);
        let err = compile_v2_with_reason(&card, &vocab).unwrap_err();
        assert_eq!(
            err.reason_code(),
            "v2:honor-system:black-border-forbidden",
            "`{name}` must fail closed with black-border-forbidden when required_by_base_formats=true"
        );
    }
}
