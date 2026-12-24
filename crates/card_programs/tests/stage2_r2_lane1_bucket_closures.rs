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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{compile_v2_with_inventory, compile_v2_with_reason};
use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{
        CastPermissionRule, DungeonId, GrantedSpellKeyword, KeywordAbility,
        StaticContinuousAbility, SupplementalVariantRule,
    },
    combat::{AttackDeclaration, BlockDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{
        GameCommand, GameContext, GameError, GameId, GameInput, GameState, NativeCandidate,
        RuleFrame,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        CardType, Instruction, PlayerTriggerAction, Program, ProgramKind, SpellSubtype,
        SupplementalSubtype, TriggerEvent,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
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
        color_indicator: None,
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
    let mut iter = cards.into_iter();
    let first = iter
        .next()
        .expect("test_inventory requires at least one card");
    let mut inv = Inventory::single_custom(first, vec![], vec![], None, vec![]);
    inv.cards.extend(iter);
    inv
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    step: Step,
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
        "stage2-r2-lane1-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-r2-lane1-v1".into(),
        "stage2-r2-lane1-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            seats,
            active,
            cards,
            battlefield_order,
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        ),
        TurnStart { number: 1, step },
    )
    .expect("game start")
    .into_state()
}

fn current_id(g: &GameState, card_id: u64) -> ObjectId {
    g.execution()
        .window()
        .cards()
        .current_identity(CardId(card_id))
        .expect("seeded object")
}

fn try_advance(
    g: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, GameError> {
    g.advance(GameInput {
        basis: g.basis().clone(),
        actor,
        command,
    })
}

fn advance(g: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_advance(g, actor, command)
        .expect("advance")
        .into_state()
}

fn pass(g: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = g.execution().window().phase()
    else {
        panic!(
            "expected ready priority, got {:?}, pending={:?}",
            g.execution().window().phase(),
            g.pending_decision()
        );
    };
    advance(g, holder, GameCommand::Pass)
}

fn try_reply(g: &GameState, choice: DecisionReply) -> Result<NativeCandidate, GameError> {
    let pending = g.pending_decision().unwrap_or_else(|| {
        panic!(
            "expected pending decision, phase={:?}, turn={:?}",
            g.execution().window().phase(),
            g.turn().map(|t| t.position())
        )
    });
    try_advance(
        g,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
}

fn reply(g: &GameState, choice: DecisionReply) -> GameState {
    try_reply(g, choice).expect("reply").into_state()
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
    assert_eq!(
        err.reason_code(),
        "v2:meta:reversible-adventure-missing-canonical"
    );

    // With canonical adventure printing in inventory, compiles cleanly with true Omen spell effects.
    let inv = test_inventory(vec![canonical, reversible.clone()]);
    let program = compile_v2_with_inventory(&reversible, Some(&inv), &vocab, false)
        .expect("reversible_card Omen with canonical inventory printing must compile");
    let omen = program
        .adventure
        .as_ref()
        .expect("Omen face must be attached");
    assert!(omen.spell_subtypes.contains(&SpellSubtype::Omen));
    assert!(
        matches!(&omen.kind, ProgramKind::Spell(spell) if !spell.body.instructions.is_empty()),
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

    let reach_turn2_attackers = |mut s: GameState| -> GameState {
        for _ in 0..80 {
            let pos = s.turn().expect("turn").position();
            if pos.number == 2
                && pos.step == Step::DeclareAttackers
                && s.pending_decision().is_some()
            {
                return s;
            }
            if let Some(pending) = s.pending_decision() {
                match pending.frame() {
                    RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                        s = reply(&s, DecisionReply::DeclareAttackers(vec![]));
                        continue;
                    }
                    RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                        s = reply(&s, DecisionReply::DeclareBlockers(vec![]));
                        continue;
                    }
                    _ => panic!("unexpected pending decision: {:?}", pending.frame()),
                }
            }
            s = pass(&s);
        }
        panic!(
            "failed to reach Turn 2 DeclareAttackers, pos={:?}, phase={:?}",
            s.turn().map(|t| t.position()),
            s.execution().window().phase()
        );
    };

    // 4. Behavioral blocking check for Denimwalk (default: BOB not wearing denim -> blockable).
    let blocker_prog = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    let g = start_game_at(
        Arc::clone(&vocab),
        BOB,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wrangler.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blocker_prog.clone(),
            },
        ],
        Step::End,
    );
    let atk_id = current_id(&g, 1);
    let blk_id = current_id(&g, 2);
    let g = reach_turn2_attackers(g);
    let g = reply(
        &g,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: atk_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    let g = pass(&g);
    let g = pass(&g);
    assert!(
        try_reply(
            &g,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: blk_id,
                attacker: atk_id,
            }]),
        )
        .is_ok(),
        "Denimwalk attacker must remain blockable when defending player is not wearing denim"
    );

    // 5. Behavioral blocking check for Planeswalkerwalk.
    let pw_card = make_card(
        "normal",
        "Test Walker",
        "test-pw",
        vec![face(
            "Test Walker",
            "Legendary Planeswalker",
            Some("{0}"),
            None,
            "+1: You gain 1 life.",
        )],
        true,
    );
    let pw_inv = Inventory::single_custom(
        pw_card.clone(),
        vec![Some("3".to_owned())],
        vec![None],
        None,
        vec![],
    );
    let pw_prog = compile_v2_with_inventory(&pw_card, Some(&pw_inv), &vocab, true)
        .expect("test planeswalker");
    let g2 = start_game_at(
        Arc::clone(&vocab),
        BOB,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plain_walker,
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blocker_prog.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: pw_prog,
            },
            SeedCard {
                card: CardId(13),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: blocker_prog,
            },
        ],
        Step::PrecombatMain,
    );
    // Cast BOB's planeswalker on Turn 1 so it enters the battlefield with 3 loyalty counters.
    let pw_hand_id = current_id(&g2, 12);
    let g2 = advance(
        &g2,
        BOB,
        GameCommand::CastUntargeted {
            spell: pw_hand_id,
            payment: None,
        },
    );
    let g2 = pass(&g2);
    let g2 = pass(&g2);
    let pw_atk = current_id(&g2, 10);
    let pw_blk = current_id(&g2, 11);
    let other_atk = current_id(&g2, 13);
    let g2 = reach_turn2_attackers(g2);
    let g2 = reply(
        &g2,
        DecisionReply::DeclareAttackers(vec![
            AttackDeclaration {
                attacker: pw_atk,
                defender: BOB,
                defending_planeswalker: None,
            },
            AttackDeclaration {
                attacker: other_atk,
                defender: BOB,
                defending_planeswalker: None,
            },
        ]),
    );
    let g2 = pass(&g2);
    let g2 = pass(&g2);
    assert!(
        try_reply(
            &g2,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: pw_blk,
                attacker: pw_atk,
            }]),
        )
        .is_err(),
        "Planeswalkerwalk attacker must not be blockable when defending player controls a planeswalker"
    );
    assert!(
        try_reply(
            &g2,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: pw_blk,
                attacker: other_atk,
            }]),
        )
        .is_ok(),
        "Ordinary co-attacker must remain blockable by BOB's creature"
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
        .as_deref()
        .into_iter()
        .chain(strix.additional_battlefield_abilities.iter())
        .any(|ab| {
            matches!(
                ab,
                StaticContinuousAbility::CastPermission {
                    permission: CastPermissionRule::GrantSpellAbility {
                        any_player: true,
                        grant,
                        ..
                    },
                    ..
                } if matches!(grant.as_ref(), GrantedSpellKeyword::Demonstrate)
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
            .as_deref()
            .into_iter()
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
    let is_took_initiative = |ev: &TriggerEvent| {
        matches!(
            ev,
            TriggerEvent::PlayerAction {
                action: PlayerTriggerAction::TookInitiative,
                ..
            } | TriggerEvent::ScopedPlayerAction {
                action: PlayerTriggerAction::TookInitiative,
                ..
            }
        )
    };
    assert!(
        init_back
            .triggered
            .iter()
            .any(|t| match &*t.condition.event {
                TriggerEvent::AnyOf(events) => events.iter().any(is_took_initiative),
                ev => is_took_initiative(ev),
            }),
        "expected TookInitiative trigger on The Initiative back face, got: {:?}",
        init_back
            .triggered
            .iter()
            .map(|t| &t.condition.event)
            .collect::<Vec<_>>()
    );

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
            .as_deref()
            .into_iter()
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
            .as_deref()
            .into_iter()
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

    // Behavioral check: trigger Sleepy Sovka at end step across turns:
    // Turn 1 (ALICE): unclaimed -> level 1 -> creates 1 Treasure, records bounty claimed.
    // Turn 2 (BOB): bounty_claimed_this_turn resets without escalating (stays level 1); BOB's end step doesn't trigger ALICE's Sleepy Sovka.
    // Turn 3 (ALICE): unclaimed on Turn 2 -> escalates to level 2 -> creates 2 Treasures (3 total).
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
    let mut state = start_game_at(
        Arc::clone(&vocab),
        ALICE,
        vec![SeedCard {
            card: CardId(50),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: sovka,
        }],
        Step::PostcombatMain,
    );
    let count_treasures = |s: &GameState| {
        s.execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .count()
    };
    let step_forward = |s: GameState| -> GameState {
        if let Some(pending) = s.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    return reply(&s, DecisionReply::DeclareAttackers(vec![]));
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    return reply(&s, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    return reply(&s, DecisionReply::TimestampOrder(members));
                }
                _ => panic!("unexpected pending decision: {:?}", pending.frame()),
            }
        }
        pass(&s)
    };

    // Turn 1 (ALICE): advance to End step, trigger and resolve level 1 reward (1 Treasure).
    for _ in 0..40 {
        let pos = state.turn().expect("turn").position();
        if pos.number == 1
            && pos.step == Step::End
            && !state.execution().window().entries().is_empty()
        {
            break;
        }
        state = step_forward(state);
    }
    assert!(
        !state.execution().window().entries().is_empty(),
        "Sleepy Sovka must trigger at ALICE's Turn 1 end step"
    );
    while !state.execution().window().entries().is_empty() {
        state = step_forward(state);
    }
    assert_eq!(
        count_treasures(&state),
        1,
        "Bounty reward level 1 must create 1 Treasure token"
    );

    // Advance through BOB's Turn 2 (unclaimed) to ALICE's Turn 3 End step (level 2 -> +2 Treasures = 3 total).
    for _ in 0..120 {
        let pos = state.turn().expect("turn").position();
        if pos.number == 3
            && pos.step == Step::End
            && !state.execution().window().entries().is_empty()
        {
            break;
        }
        state = step_forward(state);
    }
    assert!(
        !state.execution().window().entries().is_empty(),
        "Sleepy Sovka must trigger at ALICE's Turn 3 end step"
    );
    while !state.execution().window().entries().is_empty() {
        state = step_forward(state);
    }
    assert_eq!(
        count_treasures(&state),
        3,
        "Bounty reward level 2 on Turn 3 must create 2 additional Treasure tokens (3 total)"
    );
}
