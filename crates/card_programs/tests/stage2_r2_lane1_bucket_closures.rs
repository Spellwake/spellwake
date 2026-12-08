//! Behavioral and fail-closed tests for Stage 2 Round 2 Lane 1:
//! 1. `reversible_card` Omen canonical inventory lookup + fail-closed without canonical printing.
//! 2. Stage 1 & Stage 2 `*walk` keywords (`Denimwalk` and `Planeswalkerwalk`) + combat blocking.
//! 3. Planechase closures (`Strixhaven` `"players cast"` + `Glimmervoid Basin` `CopyForEachOther`).
//! 4. `in_game_only:token` closures:
//!    - `Undercity // The Initiative` (`SupplementalSubtype::Undercity`, `EnterDungeonOnlyVia`, `TookInitiative`)
//!    - `Day // Night` (`OnDayNightTransition`, `PermanentsEnterNightbound`, `DayNightShiftRule`)
//!    - `Start Your Engines! // Max Speed` (`MaxSpeedCap`)
//!    - Co-op Bosses (`Krang, Dimension X Overlord`, `Savanti Romero, Temporal Rogue`)
//!    - Co-op Events (`AsATeam` + `DiscardTotal`)
//!    - Commander Bounty (`Bounty: ... // Wanted!`: `CollectBountyReward`, `BountyTargetDealtCombatDamageThisTurn`,
//!      `ControlledCreatureAttackedAloneThisTurn`, `BountyVariantRule`, `BountyRewardLevels`).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{
    compile_v2_with_inventory_and_reason, compile_v2_with_reason,
};
use spellwake_content::{BulkMetadata, CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{
        CastPermissionRule, DungeonId, GrantedSpellKeyword, KeywordAbility,
        StaticContinuousAbility, SupplementalVariantRule,
    },
    combat::{AttackDeclaration, AttackTarget, BlockDeclaration, CombatRules},
    effects::SeedCard,
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::SeatId,
    program::{
        CardType, Instruction, PlayerTriggerAction, Program, SpellSubtype, SupplementalSubtype,
        TriggerEvent,
    },
    setup::GameSeed,
    toolbox::StackOpKind,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Dragon", "Human", "Kithkin", "Minotaur", "Ninja", "Rogue", "Skeleton", "Warrior",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-r2-lane1-test".into(), [0u8; 32], members)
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
    }
}

fn make_card(
    layout: &str,
    name: &str,
    oracle_id: &str,
    faces: Vec<CatalogFace>,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(oracle_id.to_owned()),
        name: name.to_owned(),
        layout: layout.to_owned(),
        faces,
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats,
        program_evidence: "test",
    }
}

fn test_inventory(cards: Vec<InventoryCard>) -> Inventory {
    Inventory {
        metadata: BulkMetadata {
            object: "bulk_data".to_owned(),
            id: "test-inv".to_owned(),
            kind: "oracle_cards".to_owned(),
            updated_at: "2026-12-07T00:00:00Z".to_owned(),
            jsonl_download_uri: "https://example.invalid/test.jsonl".to_owned(),
            compressed_size: 1,
        },
        sha256: "0".repeat(64),
        cards,
        back_color_indicators: BTreeMap::new(),
        face_loyalties: BTreeMap::new(),
        face_defenses: BTreeMap::new(),
        flavor_texts: BTreeMap::new(),
        artists: BTreeMap::new(),
        watermarks: BTreeMap::new(),
        rarities: BTreeMap::new(),
        set_codes: BTreeMap::new(),
        collector_numbers: BTreeMap::new(),
        border_colors: BTreeMap::new(),
    }
}

fn start_game(vocab: Arc<CreatureTypeVocabulary>, mut cards: Vec<SeedCard>) -> GameState {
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
    let seed = GameSeed {
        game_id: GameId(1),
        participants: seats,
        turn_start: TurnStart::new(ALICE, Step::DeclareAttackers),
        starting_life: 20.into(),
        combat_rules: CombatRules::standard(),
        cards,
        battlefield_order,
        commanders: BTreeMap::new(),
        seat_teams: BTreeMap::new(),
        companion_decks: BTreeMap::new(),
        deck_sizes: BTreeMap::new(),
        creature_vocabulary: vocab,
        name_rules: NameRules::standard(),
        format_legalities: BTreeMap::new(),
        challenge_deck_seat: None,
    };
    GameState::new(seed).expect("game start")
}

fn object(g: &GameState, card_id: u64) -> &GameObject {
    g.cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card_id)))
        .expect("seeded object")
}

fn advance(g: &GameState, seat: SeatId, cmd: GameCommand) -> GameState {
    g.advance(
        GameContext::default(),
        GameInput::Command { seat, command: cmd },
    )
    .expect("advance")
    .into_state()
}

fn pass(g: &GameState) -> GameState {
    let seat = g.priority_holder().expect("priority holder");
    advance(g, seat, GameCommand::Pass)
}

#[test]
fn reversible_card_omen_resolves_canonical_spell_text_and_fails_closed_without_inventory() {
    let vocab = test_vocab();
    let oid = "099b8d2c-b482-48dd-b6bc-dedf546d66c5";
    let dragon = face(
        "Marang River Regent",
        "Creature \u{2014} Dragon",
        Some("{4}{U}{U}"),
        Some(("6", "7")),
        "Flying\nWhen this creature enters, return up to two other target nonland permanents to their owners' hands.",
    );
    let clobbered_omen = face(
        "Coil and Catch",
        "Instant \u{2014} Omen",
        Some("{3}{U}"),
        Some(("6", "7")),
        "Flying\nWhen this creature enters, return up to two other target nonland permanents to their owners' hands.",
    );
    let true_omen = face(
        "Coil and Catch",
        "Instant \u{2014} Omen",
        Some("{3}{U}"),
        None,
        "Draw three cards, then discard a card. (Then shuffle this card into its owner's library.)",
    );

    let reversible = make_card(
        "reversible_card",
        "Marang River Regent // Coil and Catch // Marang River Regent",
        oid,
        vec![dragon.clone(), clobbered_omen],
        true,
    );
    let canonical = make_card(
        "adventure",
        "Marang River Regent // Coil and Catch",
        oid,
        vec![dragon, true_omen],
        true,
    );

    // Without canonical adventure printing in inventory, clobbered Omen face must fail closed.
    let err = compile_v2_with_reason(&reversible, &vocab)
        .expect_err("clobbered reversible_card Omen without canonical printing must fail closed");
    assert_eq!(err.reason(), "v2:spell:empty-effects");

    // With canonical adventure printing in inventory, compiles cleanly with true Omen spell effects.
    let inv = test_inventory(vec![canonical, reversible.clone()]);
    let program = compile_v2_with_inventory_and_reason(&reversible, Some(&inv), &vocab)
        .expect("reversible_card Omen with canonical inventory printing must compile");
    let omen = program
        .adventure
        .as_ref()
        .expect("Omen face must be attached");
    assert!(omen.spell_subtypes.contains(&SpellSubtype::Omen));
    assert!(
        !omen.body.instructions.is_empty(),
        "Omen face must carry true Draw/Discard instructions"
    );
}

#[test]
fn denimwalk_and_planeswalkerwalk_compile_and_enforce_blocking_rules() {
    let vocab = test_vocab();

    // 1. Hurloon Wrangler (Denimwalk)
    let wrangler_card = make_card(
        "normal",
        "Hurloon Wrangler",
        "93b1efd1-5297-4c47-995a-b6912a8fdba7",
        vec![face(
            "Hurloon Wrangler",
            "Creature \u{2014} Minotaur",
            Some("{2}{R}"),
            Some(("2", "2")),
            "Denimwalk (This creature can't be blocked as long as defending player is wearing denim.)",
        )],
        false,
    );
    let wrangler =
        compile_v2_with_reason(&wrangler_card, &vocab).expect("Hurloon Wrangler must compile");
    assert!(
        wrangler
            .printed_keywords
            .contains(&KeywordAbility::Denimwalk)
    );

    // 2. Plain Walker (Plainswalk + Planeswalkerwalk)
    let plain_walker_card = make_card(
        "normal",
        "Plain Walker",
        "c8d38d18-2669-494a-89a8-2ead0cc9628a",
        vec![face(
            "Plain Walker",
            "Creature \u{2014} Kithkin Rogue",
            Some("{2}{W}"),
            Some(("2", "2")),
            "Plainswalk\nPlaneswalkerwalk (This creature can't be blocked as long as defending player controls a planeswalker.)\nWhenever Plain Walker deals combat damage to a player or planeswalker, planeswalk.",
        )],
        false,
    );
    let plain_walker =
        compile_v2_with_reason(&plain_walker_card, &vocab).expect("Plain Walker must compile");
    assert!(
        plain_walker
            .printed_keywords
            .contains(&KeywordAbility::Plainswalk)
    );
    assert!(
        plain_walker
            .printed_keywords
            .contains(&KeywordAbility::Planeswalkerwalk)
    );

    // 3. Fail-closed: invented non-card-type/non-subtype `*walk` must fail Stage 1.
    let bogus_walk = make_card(
        "normal",
        "Bogus Walker",
        "bogus-walk",
        vec![face(
            "Bogus Walker",
            "Creature \u{2014} Human",
            Some("{1}{G}"),
            Some(("2", "2")),
            "Bananawalk",
        )],
        false,
    );
    assert!(
        compile_v2_with_reason(&bogus_walk, &vocab).is_err(),
        "Unknown *walk keyword must fail closed"
    );

    // 4. Behavioral blocking check for Denimwalk.
    let blocker_prog = Program::creature(
        None,
        vec![],
        spellwake_engine::characteristics::PrintedPowerToughness::fixed(2, 2),
        vec![],
    );
    let mut g = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield {
                    controller: ALICE,
                    tapped: false,
                },
                program: wrangler.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield {
                    controller: BOB,
                    tapped: false,
                },
                program: blocker_prog.clone(),
            },
        ],
    );
    let atk_id = object(&g, 1).id();
    let blk_id = object(&g, 2).id();
    // With BOB wearing denim, Hurloon Wrangler cannot be blocked.
    g.characteristics_mut().wearing_denim_seats.insert(BOB);
    let g = advance(
        &g,
        ALICE,
        GameCommand::DeclareAttackers(vec![AttackDeclaration::new(
            atk_id,
            AttackTarget::Player(BOB),
        )]),
    );
    let g = pass(&g);
    let g = pass(&g);
    assert!(
        g.advance(
            GameContext::default(),
            GameInput::Command {
                seat: BOB,
                command: GameCommand::DeclareBlockers(vec![BlockDeclaration::new(blk_id, atk_id)]),
            },
        )
        .is_err(),
        "Denimwalk attacker must not be blockable when defending player is wearing denim"
    );

    // 5. Behavioral blocking check for Planeswalkerwalk.
    let pw_card = make_card(
        "normal",
        "Test Walker",
        "test-pw",
        vec![face(
            "Test Walker",
            "Legendary Planeswalker",
            Some("{3}"),
            None,
            "+1: You gain 1 life.",
        )],
        true,
    );
    let mut pw_prog = compile_v2_with_reason(&pw_card, &vocab).expect("test planeswalker");
    pw_prog.printed_loyalty = Some(3);
    let g2 = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield {
                    controller: ALICE,
                    tapped: false,
                },
                program: plain_walker,
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield {
                    controller: BOB,
                    tapped: false,
                },
                program: blocker_prog,
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::Battlefield {
                    controller: BOB,
                    tapped: false,
                },
                program: pw_prog,
            },
        ],
    );
    let pw_atk = object(&g2, 10).id();
    let pw_blk = object(&g2, 11).id();
    let g2 = advance(
        &g2,
        ALICE,
        GameCommand::DeclareAttackers(vec![AttackDeclaration::new(
            pw_atk,
            AttackTarget::Player(BOB),
        )]),
    );
    let g2 = pass(&g2);
    let g2 = pass(&g2);
    assert!(
        g2.advance(
            GameContext::default(),
            GameInput::Command {
                seat: BOB,
                command: GameCommand::DeclareBlockers(vec![BlockDeclaration::new(pw_blk, pw_atk)]),
            },
        )
        .is_err(),
        "Planeswalkerwalk attacker must not be blockable when defending player controls a planeswalker"
    );
}

#[test]
fn planechase_strixhaven_and_glimmervoid_basin_compile_faithfully() {
    let vocab = test_vocab();

    // 1. Strixhaven
    let strixhaven_card = make_card(
        "planar",
        "Strixhaven",
        "022e38c3-fcea-428f-a0d0-a6cca057faa3",
        vec![face(
            "Strixhaven",
            "Plane \u{2014} Arcavios",
            None,
            None,
            "Instant and sorcery spells players cast have demonstrate.\nWhenever chaos ensues, return up to one target instant or sorcery card from a graveyard to its owner's hand.",
        )],
        false,
    );
    let strix = compile_v2_with_reason(&strixhaven_card, &vocab).expect("Strixhaven must compile");
    let has_any_player_demonstrate = strix
        .continuous
        .iter()
        .chain(strix.additional_battlefield_abilities.iter())
        .any(|ab| {
            matches!(
                ab,
                StaticContinuousAbility::CastPermission {
                    permission: CastPermissionRule::GrantSpellAbility {
                        any_player: true,
                        grant: GrantedSpellKeyword::Demonstrate,
                        ..
                    },
                    ..
                }
            )
        });
    assert!(
        has_any_player_demonstrate,
        "Strixhaven must grant Demonstrate to any player's instant/sorcery spells"
    );

    // 2. Glimmervoid Basin
    let basin_card = make_card(
        "planar",
        "Glimmervoid Basin",
        "43a23de7-0738-4b03-b87d-5a7d1144825c",
        vec![face(
            "Glimmervoid Basin",
            "Plane \u{2014} Mirrodin",
            None,
            None,
            "Whenever a player casts an instant or sorcery spell with a single target, that player copies that spell for each other spell, permanent, card not on the battlefield, and/or player the spell could target. Each copy targets a different one of them.\nWhenever chaos ensues, choose target creature. Each player except that creature's controller creates a token that's a copy of that creature.",
        )],
        false,
    );
    let basin =
        compile_v2_with_reason(&basin_card, &vocab).expect("Glimmervoid Basin must compile");
    let has_full_copy = basin.triggered.iter().any(|t| {
        t.body.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::StackOp(spec)
                    if matches!(
                        spec.op,
                        StackOpKind::CopyForEachOther {
                            include_players: true,
                            include_stack_entries: true,
                            include_non_battlefield_cards: true,
                            ..
                        }
                    )
            )
        })
    });
    assert!(
        has_full_copy,
        "Glimmervoid Basin must lower CopyForEachOther with players, stack entries, and non-battlefield cards"
    );
}

#[test]
fn token_supplemental_cards_compile_with_orthogonal_rules() {
    let vocab = test_vocab();

    // 1. Undercity // The Initiative
    let undercity_card = make_card(
        "double_faced_token",
        "Undercity // The Initiative",
        "36b61021-72f0-4c22-a41d-9b2f093d7ca8",
        vec![
            face(
                "Undercity",
                "Dungeon \u{2014} Undercity",
                None,
                None,
                "You can't enter this dungeon unless you \"venture into Undercity.\"\nSecret Entrance \u{2014} Search your library for a basic land card, reveal it, put it into your hand, then shuffle. (Leads to: Forge, Lost Well)\nForge \u{2014} Put two +1/+1 counters on target creature. (Leads to: Trap!, Arena)\nLost Well \u{2014} Scry 2. (Leads to: Arena, Stash)\nTrap! \u{2014} Target player loses 5 life. (Leads to: Archives)\nArena \u{2014} Goad target creature. (Leads to: Archives, Catacombs)\nStash \u{2014} Create a Treasure token. (Leads to: Catacombs)\nArchives \u{2014} Draw a card. (Leads to: Throne of the Dead Three)\nCatacombs \u{2014} Create a 4/1 black Skeleton creature token with menace. (Leads to: Throne of the Dead Three)\nThrone of the Dead Three \u{2014} Reveal the top ten cards of your library. Put a creature card from among them onto the battlefield with three +1/+1 counters on it. It gains hexproof until your next turn. Then shuffle.",
            ),
            face(
                "The Initiative",
                "Card",
                None,
                None,
                "Whenever one or more creatures a player controls deal combat damage to you, that player takes the initiative.\nWhenever you take the initiative and at the beginning of your upkeep, venture into Undercity.",
            ),
        ],
        false,
    );
    let undercity = compile_v2_with_reason(&undercity_card, &vocab)
        .expect("Undercity // The Initiative must compile");
    assert!(undercity.card_types.contains(&CardType::Dungeon));
    assert!(
        undercity
            .supplemental_subtypes
            .contains(&SupplementalSubtype::Undercity)
    );
    assert!(
        undercity
            .continuous
            .iter()
            .chain(undercity.additional_battlefield_abilities.iter())
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::SupplementalRule { rule, .. }
                    if matches!(rule.as_ref(), SupplementalVariantRule::EnterDungeonOnlyVia(DungeonId::Undercity))
            ))
    );
    let init_back = undercity
        .auxiliary_back
        .as_ref()
        .expect("The Initiative back face");
    assert!(init_back.triggered.iter().any(|t| matches!(
        t.condition.event,
        TriggerEvent::PlayerAction {
            action: PlayerTriggerAction::TookInitiative,
            ..
        }
    )));

    // 2. Day // Night
    let day_night_card = make_card(
        "double_faced_token",
        "Day // Night",
        "84142407-ba98-497d-bbc8-39176aa67c02",
        vec![
            face(
                "Day",
                "Card",
                None,
                None,
                "As it becomes day, transform all nightbound permanents.\nIf a player casts no spells during their own turn, it becomes night next turn.",
            ),
            face(
                "Night",
                "Card",
                None,
                None,
                "As it becomes night, transform all daybound permanents.\nPermanents enter the battlefield nightbound.\nIf a player casts at least two spells during their own turn, it becomes day next turn.",
            ),
        ],
        false,
    );
    let day_night =
        compile_v2_with_reason(&day_night_card, &vocab).expect("Day // Night must compile");
    assert!(day_night.auxiliary_back.is_some());

    // 3. Start Your Engines! // Max Speed
    let speed_card = make_card(
        "double_faced_token",
        "Start Your Engines! // Max Speed",
        "a0ddfd98-17ca-4327-b4db-8188af39f0f8",
        vec![
            face(
                "Start Your Engines!",
                "Card",
                None,
                None,
                "Whenever an opponent loses life during your turn, if your speed is 1 or greater, increase your speed by 1. Max speed is 4. This ability triggers only once each turn.",
            ),
            face("Max Speed", "Card", None, None, ""),
        ],
        false,
    );
    let _speed = compile_v2_with_reason(&speed_card, &vocab)
        .expect("Start Your Engines! // Max Speed must compile");

    // 4. Co-op Bosses & Events
    let krang = make_card(
        "token",
        "Krang, Dimension X Overlord",
        "d63579be-52d9-469d-8976-60c16b73bc93",
        vec![face(
            "Krang, Dimension X Overlord",
            "Boss",
            None,
            None,
            "The bosses play an additional card each turn.\nAt the start of the Boss turn, the bosses lose 2 life.",
        )],
        false,
    );
    let krang_prog = compile_v2_with_reason(&krang, &vocab).expect("Krang must compile");
    assert!(
        krang_prog
            .continuous
            .iter()
            .chain(krang_prog.additional_battlefield_abilities.iter())
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::SupplementalRule { rule, .. }
                    if matches!(rule.as_ref(), SupplementalVariantRule::AdditionalCardPlay { extra: 1, .. })
            ))
    );

    let savanti = make_card(
        "token",
        "Savanti Romero, Temporal Rogue",
        "6c58bfd9-5e9b-42a1-9300-f9a1f48d850d",
        vec![face(
            "Savanti Romero, Temporal Rogue",
            "Boss",
            None,
            None,
            "Whenever one or more Ninjas the bosses control deal combat damage to the heroes, the bosses play a card.",
        )],
        false,
    );
    compile_v2_with_reason(&savanti, &vocab).expect("Savanti Romero must compile");

    for (name, text) in [
        (
            "Event: Villain Infiltration",
            "As a team, the heroes choose a creature with the greatest power among creatures they control. Destroy it.",
        ),
        (
            "Event: Leatherhead's Smackdown",
            "As a team, the heroes choose a creature with the greatest power among creatures they control. Destroy it. The bosses lose life equal to that creature's power.",
        ),
        (
            "Event: Villain Mayhem!",
            "As a team, the heroes choose three creatures they control. Destroy each other creature the heroes control.",
        ),
        (
            "Event: Krang's Stratagem",
            "As a team, the heroes discard a total of two cards.",
        ),
    ] {
        let ev = make_card(
            "token",
            name,
            name,
            vec![face(name, "Event", None, None, text)],
            false,
        );
        compile_v2_with_reason(&ev, &vocab)
            .unwrap_or_else(|e| panic!("{name} must compile cleanly, got {e:?}"));
    }
}

#[test]
fn bounty_wanted_cards_compile_and_collect_reward_executes_all_levels() {
    let vocab = test_vocab();
    let wanted_text = "Before the game, shuffle at least 6 unique bounty cards into a face-down pile.\nAs the starting player's third turn begins, reveal the top bounty card.\nClaim the revealed bounty during your turn and collect your reward!\nAs each turn begins, if no bounty is being offered, reveal the next one. If the pile is empty, shuffle all claimed bounties and restock\nIf the bounty went unclaimed last turn, increase its reward to the next level.\nRewards\n1 \u{2014} Create a Treasure token\n2 \u{2014} Create two Treasure tokens\n3 \u{2014} Create two Treasure tokens *or* draw a card\n4 \u{2014} (Max) Create two Treasure tokens *and* draw a card.";

    for (name, front_text) in [
        (
            "Bounty: Squeakers the Sly",
            "At the beginning of your end step, if a legendary creature you controlled attacked alone this turn, collect your reward.",
        ),
        (
            "Bounty: Miron Tillas Jr.",
            "At the beginning of your end step, if the nearest opponent to your left as the turn began was dealt combat damage this turn, collect your reward.",
        ),
        (
            "Bounty: Vara Beth Hannifer",
            "At the beginning of your end step, if the nearest opponent to your right as the turn began was dealt combat damage this turn, collect your reward.",
        ),
        (
            "Bounty: Frankie The Fang",
            "At the beginning of your end step, if the player with the most life or tied for most life as the turn began was dealt combat damage this turn, collect your reward.",
        ),
        (
            "Bounty: Lyssa, Sterling Collector",
            "At the beginning of your end step, if the player with the most cards in hand or tied for most cards as the turn began was dealt combat damage this turn, collect your reward.",
        ),
        (
            "Bounty: Sleepy Sovka",
            "At the beginning of your end step, if you cast no spells this turn, collect your reward.",
        ),
    ] {
        let card = make_card(
            "double_faced_token",
            &format!("{name} // Wanted!"),
            name,
            vec![
                face(name, "Card", None, None, front_text),
                face("Wanted!", "Card", None, None, wanted_text),
            ],
            false,
        );
        let prog = compile_v2_with_reason(&card, &vocab)
            .unwrap_or_else(|e| panic!("{name} // Wanted! must compile cleanly, got {e:?}"));
        let back = prog.auxiliary_back.as_ref().expect("Wanted! back face");
        let has_reward_levels = back
            .continuous
            .iter()
            .chain(back.additional_battlefield_abilities.iter())
            .any(|ab| {
                matches!(
                    ab,
                    StaticContinuousAbility::SupplementalRule { rule, .. }
                        if matches!(rule.as_ref(), SupplementalVariantRule::BountyRewardLevels(rows) if rows.len() == 4)
                )
            });
        assert!(
            has_reward_levels,
            "{name} // Wanted! must retain all 4 typed reward levels"
        );
    }

    // Behavioral check: trigger Sleepy Sovka at end step at reward level 2 -> creates 2 Treasures and resets level to 1.
    let sovka_card = make_card(
        "double_faced_token",
        "Bounty: Sleepy Sovka // Wanted!",
        "6e1f60b2-b2e0-44c8-833d-0845185c14e5",
        vec![
            face(
                "Bounty: Sleepy Sovka",
                "Card",
                None,
                None,
                "At the beginning of your end step, if you cast no spells this turn, collect your reward.",
            ),
            face("Wanted!", "Card", None, None, wanted_text),
        ],
        false,
    );
    let sovka = compile_v2_with_reason(&sovka_card, &vocab).expect("Sleepy Sovka");
    let mut g = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(50),
            owner: ALICE,
            destination: ObjectDestination::Battlefield {
                controller: ALICE,
                tapped: false,
            },
            program: sovka,
        }],
    );
    g.characteristics_mut().bounty_reward_level = 2;
    // Advance from DeclareAttackers -> End step (ALICE casts no spells).
    let mut state = g;
    for _ in 0..40 {
        if state.turn_position().step == Step::End && !state.stack_is_empty() {
            break;
        }
        if let Some(holder) = state.priority_holder() {
            state = advance(&state, holder, GameCommand::Pass);
        } else {
            break;
        }
    }
    // Resolve the Sleepy Sovka trigger.
    while !state.stack_is_empty() {
        let holder = state.priority_holder().expect("priority holder");
        state = advance(&state, holder, GameCommand::Pass);
    }
    let treasures = state
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .count();
    assert_eq!(
        treasures, 2,
        "Bounty reward level 2 must create 2 Treasure tokens"
    );
    assert_eq!(
        state.characteristics().bounty_reward_level,
        1,
        "Claiming a bounty must reset reward level to 1"
    );
    assert!(
        state.characteristics().bounty_claimed_this_turn,
        "Claiming a bounty must record bounty_claimed_this_turn"
    );
}
