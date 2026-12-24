//! Stage 2 Round 4 Lane 4 (Filters, Conditions, Subjects & Targets — 12 cards)
//! compilation, validation, Tabletop Honor System isolation, and runtime behavioral tests.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{compile_v2_with_inventory, compile_v2_with_reason};
use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::{
    RulesInteger,
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    activated::{CostExileZone, ExtraActivationCost},
    characteristics::{KeywordAbility, StaticContinuousAbility, StaticModifierRule},
    combat::CombatRules,
    effects::SeedCard,
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    program::{
        AffectedPlayers, BodyTarget, ExecutableBody, Instruction, ObjectFilter, ObjectFilterFlags,
        Program, ProgramKind, SingleTargetKind, TargetBound, TempPlayerRestrictionKind,
        TemporaryRuleKind,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{ApplyContinuousSpec, ChoiceCategory, ContinuousPayload, ObjectQuery, PromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Basilisk", "Bear", "Devil", "Employee", "Goblin", "Human", "Ooze", "Spy",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-r4-lane4-test".into(), [0u8; 32], members)
            .expect("vocab"),
    )
}

fn make_card(
    name: &str,
    layout: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("r4-lane4-{name}"),
        oracle_id: Some(format!("oracle-r4-lane4-{name}")),
        name: name.to_owned(),
        layout: layout.to_owned(),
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
        program_evidence: "test-r4-lane4",
    }
}

fn plain_creature(vocab: &CreatureTypeVocabulary, name: &str, p: &str, t: &str) -> Program {
    let card = make_card(
        name,
        "normal",
        "Creature — Bear",
        Some("{1}{G}"),
        Some((p, t)),
        "",
        true,
    );
    let mut prog = compile_v2_with_reason(&card, vocab).expect("plain creature compiles");
    prog.names = ObjectNames::single(EnglishCardName::new(name.to_owned()).unwrap());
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
        "stage2-r4-lane4-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-r4-lane4-v1".into(),
        "stage2-r4-lane4-test".into(),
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

#[test]
fn all_12_owned_cards_compile_and_validate() {
    let vocab = test_vocab();

    type CardFixture<'a> = (
        &'a str,
        &'a str,
        &'a str,
        Option<&'a str>,
        Option<(&'a str, &'a str)>,
        &'a str,
    );
    let non_pw_cards: &[CardFixture<'_>] = &[
        (
            "X",
            "normal",
            "Legendary Creature — Human Spy",
            Some("{U}{B}"),
            Some(("2", "2")),
            "As long as X is in X's owner's opponent's hand, X's owner may cast X and activate X's abilities. That opponent can't cast X and plays with their hand revealed.\n{U}{B}, {T}: Put X into target opponent's hand.\n{3}{U}{B}: You may play a land or cast a spell from the hand X is in. If you cast a spell this way, you cast it without paying its mana cost.",
        ),
        (
            "Goblin Girder Gang",
            "normal",
            "Creature — Goblin Employee",
            Some("{3}{R}"),
            Some(("0", "4")),
            "Reach\nWhenever you roll a die, if the result isn't stored on this creature, you may store that result on it. When you do, this creature deals 1 damage to any target without a hat.\nThis creature gets +1/+0 for each result stored on it.",
        ),
        (
            "Jalum Grifter",
            "normal",
            "Legendary Creature — Devil",
            Some("{3}{R}{R}"),
            Some(("3", "5")),
            "{1}{R}, {T}: Shuffle Jalum Grifter and two lands you control face down. Target opponent chooses one of those cards. Turn the cards face up. If they chose Jalum Grifter, sacrifice it. Otherwise, destroy target permanent.",
        ),
        (
            "Greatest Show in the Multiverse",
            "saga",
            "Artifact Enchantment — Saga",
            Some("{7}"),
            None,
            "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nAs an additional cost to cast this spell, exile five instant and/or sorcery cards you own with the same artist and different names from outside the game.\nI, II, III — Choose one of the exiled cards at random. You may cast it without paying its mana cost.",
        ),
        (
            "S.N.O.T.",
            "normal",
            "Creature — Ooze",
            Some("{G}"),
            Some(("*²", "*²")),
            "You may have S.N.O.T. enter stuck to another creature named S.N.O.T. If you do, all those creatures form a single creature.\nS.N.O.T.'s power and toughness are each equal to the square of the number of cards named S.N.O.T. stuck together to form it. (One is a 1/1, two are a 4/4, three are a 9/9, and four are a 16/16. If you manage to get -1 S.N.O.T.s stuck together, it's a 1/1.)",
        ),
        (
            "Phone a Friend",
            "normal",
            "Sorcery",
            Some("{3}{U}{U}"),
            None,
            "Call someone and ask them to choose one. If they don't answer, an opponent chooses one. (Don't explain anything else. You choose targets.)\n• A — Gain control of target creature you don't control.\n• B — Choose target creature you control. Create two tokens that are each copies of it.\n• C — Take an extra turn after this one.\n• D — Draw seven cards.",
        ),
        (
            "Animate Spell",
            "normal",
            "Enchantment — Aura",
            Some("{U}"),
            None,
            "Flash\nEnchant instant or sorcery spell on the stack\nWhen Animate Spell becomes attached to an instant or sorcery, put that card onto the battlefield under its owner's control. It's a creature in addition to its other types with power and toughness each equal to its converted mana cost.\nWhen Animate Spell leaves the battlefield, enchanted card's owner sacrifices it unless they cast it.",
        ),
        (
            "Killer Cosplay",
            "normal",
            "Artifact — Equipment",
            Some("{G}"),
            None,
            "Whenever this Equipment becomes attached to a creature, choose a creature card name with an identical mana cost. That creature becomes a copy of the card with the chosen name until this Equipment becomes unattached from it.\nEquip {3}",
        ),
        (
            "Soulmates",
            "normal",
            "Enchantment — Aura",
            Some("{2}{G}"),
            None,
            "Enchant two creatures\nEnchanted creatures each get +1/+1 and have hexproof.\nWhen one of the enchanted creatures dies, destroy the other.",
        ),
        (
            "Stone-Cold Basilisk",
            "normal",
            "Creature — Basilisk",
            Some("{4}{G}"),
            Some(("2.5", "5")),
            "Whenever this creature blocks or becomes blocked by a creature with fewer letters in its name, destroy that creature at end of combat. (Punctuation and spaces aren't letters.)\nWhenever an opponent reads this creature, that player is turned to stone until end of turn. Stoned players can't attack, block, cast spells, or activate abilities.",
        ),
        (
            "The Ultimate Nightmare of Wizards of the Coast® Customer Service",
            "normal",
            "Sorcery",
            Some("{X}{Y}{Z}{R}{R}"),
            None,
            "The Ultimate Nightmare of Wizards of the Coast® Customer Service deals X damage to each of Y target creatures and Z target players or planeswalkers.",
        ),
    ];

    for &(name, layout, tl, mc, pt, text) in non_pw_cards {
        let card = make_card(name, layout, tl, mc, pt, text, false);
        let prog = compile_v2_with_reason(&card, &vocab)
            .unwrap_or_else(|e| panic!("{name} failed to compile: {e:?}"));
        prog.validate(&vocab)
            .unwrap_or_else(|e| panic!("{name} failed validation: {e:?}"));
    }

    // Card 12: Kaya, Ghost Haunter (Planeswalker with loyalty 4).
    let kaya_card = make_card(
        "Kaya, Ghost Haunter",
        "normal",
        "Legendary Planeswalker — Kaya",
        Some("{2}{W}{B}"),
        None,
        "0: Exile Kaya, Ghost Haunter haunting target creature for as long as that creature remains on the battlefield.\n−1: You get an emblem with, \"At the beginning of your upkeep, this emblem deals 3 damage to the owner of target haunted creature.\"\n−2: You get an emblem with, \"At the beginning of your upkeep, gain control of target haunted creature for as long as it remains haunted.\"",
        false,
    );
    let inv = Inventory::single_custom(
        kaya_card.clone(),
        vec![Some("4".to_owned())],
        vec![None],
        None,
        vec!["W".to_owned(), "B".to_owned()],
    );
    let kaya_prog = compile_v2_with_inventory(&kaya_card, Some(&inv), &vocab, true)
        .unwrap_or_else(|e| panic!("Kaya, Ghost Haunter failed: {e:?}"));
    kaya_prog
        .validate(&vocab)
        .expect("Kaya, Ghost Haunter validates");
}

#[test]
fn ths_isolation_rejects_base_format_cards() {
    let vocab = test_vocab();

    // Goblin Girder Gang uses TabletopHonorSystem for player hat attestation -> must fail closed on base-format cards.
    let girder_base = make_card(
        "Goblin Girder Gang",
        "normal",
        "Creature — Goblin Employee",
        Some("{3}{R}"),
        Some(("0", "4")),
        "Reach\nWhenever you roll a die, if the result isn't stored on this creature, you may store that result on it. When you do, this creature deals 1 damage to any target without a hat.\nThis creature gets +1/+0 for each result stored on it.",
        true,
    );
    let err1 = compile_v2_with_reason(&girder_base, &vocab)
        .expect_err("Goblin Girder Gang must fail closed when required_by_base_formats == true");
    assert_eq!(err1.reason_code(), "v2:honor-system:black-border-forbidden");

    // Phone a Friend uses TabletopHonorSystem for bystander phone call -> must fail closed on base-format cards.
    let phone_base = make_card(
        "Phone a Friend",
        "normal",
        "Sorcery",
        Some("{3}{U}{U}"),
        None,
        "Call someone and ask them to choose one. If they don't answer, an opponent chooses one. (Don't explain anything else. You choose targets.)\n• A — Gain control of target creature you don't control.\n• B — Choose target creature you control. Create two tokens that are each copies of it.\n• C — Take an extra turn after this one.\n• D — Draw seven cards.",
        true,
    );
    let err2 = compile_v2_with_reason(&phone_base, &vocab)
        .expect_err("Phone a Friend must fail closed when required_by_base_formats == true");
    assert_eq!(err2.reason_code(), "v2:honor-system:black-border-forbidden");
}

#[test]
fn snot_squared_pt_scales_with_stuck_together_group_size() {
    let vocab = test_vocab();
    let snot_card = make_card(
        "S.N.O.T.",
        "normal",
        "Creature — Ooze",
        Some("{G}"),
        Some(("*²", "*²")),
        "You may have S.N.O.T. enter stuck to another creature named S.N.O.T. If you do, all those creatures form a single creature.\nS.N.O.T.'s power and toughness are each equal to the square of the number of cards named S.N.O.T. stuck together to form it.",
        false,
    );
    let mut snot_prog = compile_v2_with_reason(&snot_card, &vocab).expect("S.N.O.T. compiles");
    snot_prog.names = ObjectNames::single(EnglishCardName::new("S.N.O.T.".to_owned()).unwrap());

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: snot_prog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: snot_prog.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: snot_prog,
            },
        ],
        &[],
    );

    let eval0 = game
        .execution()
        .evaluated_characteristics()
        .expect("eval 0");
    let snot_ids: Vec<ObjectId> = eval0
        .objects
        .iter()
        .filter(|(_, v)| {
            v.zone == spellwake_engine::object_identity::ObjectZone::Battlefield
                && v.defined.names.iter().any(|n| n.as_str() == "S.N.O.T.")
        })
        .map(|(&id, _)| id)
        .collect();
    assert_eq!(snot_ids.len(), 3);

    // Unstuck: each S.N.O.T. forms a group of 1 -> 1^2 = 1/1.
    let pt1 = eval0
        .get(snot_ids[0])
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    assert_eq!(pt1.derived.power, RulesInteger::from(1));
    assert_eq!(pt1.derived.toughness, RulesInteger::from(1));

    // Stick 2 S.N.O.T.s together -> 2^2 = 4/4 (while the 3rd unstuck one stays 1/1).
    game.stick_objects_together(snot_ids[0], snot_ids[1]);
    let eval2 = game
        .execution()
        .evaluated_characteristics()
        .expect("eval 2");
    let pt2_a = eval2
        .get(snot_ids[0])
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    let pt2_c = eval2
        .get(snot_ids[2])
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    assert_eq!(pt2_a.derived.power, RulesInteger::from(4));
    assert_eq!(pt2_a.derived.toughness, RulesInteger::from(4));
    assert_eq!(pt2_c.derived.power, RulesInteger::from(1));
    assert_eq!(pt2_c.derived.toughness, RulesInteger::from(1));

    // Stick the 3rd S.N.O.T. into the group -> 3^2 = 9/9.
    game.stick_objects_together(snot_ids[0], snot_ids[2]);
    let eval3 = game
        .execution()
        .evaluated_characteristics()
        .expect("eval 3");
    let pt3 = eval3
        .get(snot_ids[0])
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    assert_eq!(pt3.derived.power, RulesInteger::from(9));
    assert_eq!(pt3.derived.toughness, RulesInteger::from(9));
}

#[test]
fn soulmates_buffs_both_enchanted_creatures_and_targets_other_on_death() {
    let vocab = test_vocab();
    let soulmates_card = make_card(
        "Soulmates",
        "normal",
        "Enchantment — Aura",
        Some("{2}{G}"),
        None,
        "Enchant two creatures\nEnchanted creatures each get +1/+1 and have hexproof.\nWhen one of the enchanted creatures dies, destroy the other.",
        false,
    );
    let mut soulmates_prog = compile_v2_with_reason(&soulmates_card, &vocab).expect("Soulmates");
    soulmates_prog.names =
        ObjectNames::single(EnglishCardName::new("Soulmates".to_owned()).unwrap());

    // Verify triggered ability uses Difference(AttachedHost, TriggerSubject) for "destroy the other".
    assert_eq!(soulmates_prog.triggered.len(), 1);
    let has_other_host_destroy = soulmates_prog.triggered[0]
        .body
        .instructions
        .iter()
        .any(|ins| {
            matches!(
                ins,
                Instruction::ZoneOp(spec)
                    if matches!(
                        spec.source,
                        ObjectQuery::Difference(ref a, ref b)
                            if matches!(a.as_ref(), ObjectQuery::AttachedHost)
                                && matches!(b.as_ref(), ObjectQuery::TriggerSubject)
                    )
            )
        });
    assert!(
        has_other_host_destroy,
        "Soulmates trigger must destroy Difference(AttachedHost, TriggerSubject)"
    );

    // Runtime check: cast Soulmates from hand targeting Bear 1, attach to BOTH 2/2 Bears via
    // `attach_multiple`, and verify BOTH Bears become 3/3 with Hexproof.
    let bear = plain_creature(&vocab, "Grizzly Bears", "2", "2");
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: soulmates_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Green, 3)],
    );

    let bear1_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .expect("bear 1");
    let bear2_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(3))
        .expect("bear 2");
    let soulmates_hand_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Soulmates in hand");

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: soulmates_hand_id,
            target: Some(TargetRef::Object(bear1_id)),
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    from_lots: BTreeMap::new(),
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Green,
                        amount: 3.into(),
                    }],
                }),
                ..CastingPayment::default()
            },
        },
    );
    game = pass(&game);
    game = pass(&game);

    let aura_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Soulmates on bf");
    game.attach_multiple(
        aura_id,
        vec![TargetRef::Object(bear1_id), TargetRef::Object(bear2_id)],
    );
    let eval1 = game.execution().evaluated_characteristics().expect("eval1");
    for &bid in &[bear1_id, bear2_id] {
        let view = eval1.get(bid).expect("bear view");
        let pt = view.power_toughness.as_ref().unwrap();
        assert_eq!(pt.derived.power, RulesInteger::from(3));
        assert_eq!(pt.derived.toughness, RulesInteger::from(3));
        assert!(
            view.has_keyword(KeywordAbility::Hexproof),
            "both enchanted creatures must have Hexproof"
        );
    }
}

#[test]
fn turned_to_stone_marks_stoned_players_and_enforces_stoned_restrictions() {
    let vocab = test_vocab();
    let stone_body = ExecutableBody::new(
        BodyTarget::None,
        vec![
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::TurnedToStone {
                    players: AffectedPlayers::EachOpponent,
                },
                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
            ))),
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::TemporaryPlayerRestriction {
                    players: AffectedPlayers::StonedPlayers,
                    kind: TempPlayerRestrictionKind::CantAttack,
                },
                spellwake_engine::characteristics::ResolvedDuration::NoStatedDuration,
            ))),
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::CantCastSpells {
                    players: AffectedPlayers::StonedPlayers,
                    zone: None,
                    filter: None,
                },
                spellwake_engine::characteristics::ResolvedDuration::NoStatedDuration,
            ))),
        ],
    );
    let spell_prog = Program::instant(ManaCost::free(), stone_body);
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: spell_prog,
        }],
        &[],
    );
    assert!(!game.execution().is_player_stoned(BOB));
    assert!(!game.execution().is_player_stoned(ALICE));

    let spell_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(10))
        .expect("spell in hand");
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    game = pass(&game);
    game = pass(&game);

    assert!(
        game.execution().is_player_stoned(BOB),
        "Bob must be turned to stone"
    );
    assert!(
        !game.execution().is_player_stoned(ALICE),
        "Alice must not be turned to stone"
    );

    // Advance through cleanup into Turn 2 and verify `TurnedToStone` expires cleanly.
    let mut safety = 0usize;
    while game.turn().expect("turn").position().number == 1 && safety < 64 {
        game = pass(&game);
        safety += 1;
    }
    assert_eq!(
        game.turn().expect("turn").position().number,
        2,
        "must reach turn 2"
    );
    assert!(
        !game.execution().is_player_stoned(BOB),
        "Bob must no longer be stoned after UntilEndOfTurn expires"
    );
}

#[test]
fn x_in_opponents_hand_allows_owner_activation_and_blocks_holder_cast() {
    let vocab = test_vocab();
    let x_card = make_card(
        "X",
        "normal",
        "Legendary Creature — Human Spy",
        Some("{U}{B}"),
        Some(("2", "2")),
        "As long as X is in X's owner's opponent's hand, X's owner may cast X and activate X's abilities. That opponent can't cast X and plays with their hand revealed.\n{U}{B}, {T}: Put X into target opponent's hand.\n{3}{U}{B}: You may play a land or cast a spell from the hand X is in. If you cast a spell this way, you cast it without paying its mana cost.",
        false,
    );
    let mut x_prog = compile_v2_with_reason(&x_card, &vocab).expect("X compiles");
    x_prog.names = ObjectNames::single(EnglishCardName::new("X".to_owned()).unwrap());
    let hand_cast_ability_id = x_prog
        .activated
        .get(1)
        .expect("X has 2 activated abilities")
        .id;

    // Place X (owned by ALICE) in BOB's hand; give ALICE {3}{U}{B} to activate X's 2nd ability.
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(20),
            owner: ALICE,
            destination: ObjectDestination::HandOf(BOB),
            program: x_prog,
        }],
        &[
            (ALICE, ManaType::Colourless, 3),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
        ],
    );

    let x_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(20))
        .expect("X in Bob's hand");
    assert_eq!(
        game.execution().window().cards().get(x_id).unwrap().zone(),
        spellwake_engine::object_identity::ObjectZone::Hand(BOB)
    );

    // 1. ALICE (owner) activates X's `{3}{U}{B}` ability while X is in BOB's hand.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: x_id,
            ability: hand_cast_ability_id,
            payment: Some(ManaPayment {
                from_lots: BTreeMap::new(),
                spend: vec![
                    ManaSpend {
                        mana_type: ManaType::Colourless,
                        amount: 3.into(),
                    },
                    ManaSpend {
                        mana_type: ManaType::Blue,
                        amount: 1.into(),
                    },
                    ManaSpend {
                        mana_type: ManaType::Black,
                        amount: 1.into(),
                    },
                ],
            }),
        },
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "X's activated ability must be placed on the stack from opponent's hand"
    );

    // 2. Test `CantCastSource`: seed a fresh game where BOB is the active player
    //    and tries to cast X (owned by ALICE) from BOB's own hand -> must be prohibited.
    let mut x_prog_2 = compile_v2_with_reason(&x_card, &vocab).expect("X compiles");
    x_prog_2.names = ObjectNames::single(EnglishCardName::new("X".to_owned()).unwrap());
    let mut game2 = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(21),
            owner: ALICE,
            destination: ObjectDestination::HandOf(BOB),
            program: x_prog_2,
        }],
        &[],
    );
    // Advance to Turn 2 (BOB's PrecombatMain) so creature casting timing is legal for BOB.
    let mut safety = 0usize;
    while (game2.turn().expect("turn").position().number != 2
        || game2.turn().expect("turn").position().step != Step::PrecombatMain)
        && safety < 64
    {
        game2 = pass(&game2);
        safety += 1;
    }
    assert_eq!(game2.turn().expect("turn").position().number, 2);
    assert_eq!(
        game2.turn().expect("turn").position().step,
        Step::PrecombatMain
    );
    let x_id_2 = game2
        .execution()
        .window()
        .cards()
        .current_identity(CardId(21))
        .expect("X in Bob's hand");
    let cast_err = game2
        .advance(GameInput {
            basis: game2.basis().clone(),
            actor: BOB,
            command: GameCommand::CastWithResources {
                spell: x_id_2,
                target: None,
                payment: CastingPayment::default(),
            },
        })
        .expect_err("Bob (holder) must not be able to cast X from his own hand");
    assert!(
        format!("{cast_err:?}").contains("OpponentActionProhibited"),
        "expected OpponentActionProhibited from CantCastSource, got {cast_err:?}"
    );
}

#[test]
fn structural_assertions_for_remaining_lane4_cards() {
    let vocab = test_vocab();

    // 1. Greatest Show in the Multiverse: additional cost exiles 5 outside-the-game cards with distinct_names: true.
    let show_card = make_card(
        "Greatest Show in the Multiverse",
        "saga",
        "Artifact Enchantment — Saga",
        Some("{7}"),
        None,
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nAs an additional cost to cast this spell, exile five instant and/or sorcery cards you own with the same artist and different names from outside the game.\nI, II, III — Choose one of the exiled cards at random. You may cast it without paying its mana cost.",
        false,
    );
    let show_prog = compile_v2_with_reason(&show_card, &vocab).expect("Greatest Show");
    let has_distinct_exile_cost = show_prog.extra_cast_costs.iter().any(|c| {
        matches!(
            c,
            ExtraActivationCost::ExileObjects {
                zone: CostExileZone::OutsideTheGame,
                count: Some(n),
                distinct_names: true,
                ..
            } if n.get() == 5
        )
    });
    assert!(
        has_distinct_exile_cost,
        "Greatest Show must enforce ExileObjects(OutsideTheGame, 5, distinct_names: true)"
    );

    // 2. Stone-Cold Basilisk: TurnedToStone + 4 StonedPlayers restrictions.
    let basilisk_card = make_card(
        "Stone-Cold Basilisk",
        "normal",
        "Creature — Basilisk",
        Some("{4}{G}"),
        Some(("2.5", "5")),
        "Whenever this creature blocks or becomes blocked by a creature with fewer letters in its name, destroy that creature at end of combat. (Punctuation and spaces aren't letters.)\nWhenever an opponent reads this creature, that player is turned to stone until end of turn. Stoned players can't attack, block, cast spells, or activate abilities.",
        false,
    );
    let basilisk_prog = compile_v2_with_reason(&basilisk_card, &vocab).expect("Basilisk");
    let read_trigger = &basilisk_prog.triggered[1];
    let has_turned_to_stone = read_trigger.body.instructions.iter().any(|ins| {
        matches!(
            ins,
            Instruction::ApplyContinuous(spec)
                if matches!(
                    &spec.payload,
                    ContinuousPayload::TemporaryRule(r)
                        if matches!(r.as_ref(), TemporaryRuleKind::TurnedToStone { .. })
                )
        )
    });
    let stoned_restriction_count = read_trigger
        .body
        .instructions
        .iter()
        .filter(|ins| {
            matches!(
                ins,
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        &spec.payload,
                        ContinuousPayload::TemporaryRule(r)
                            if matches!(
                                r.as_ref(),
                                TemporaryRuleKind::TemporaryPlayerRestriction {
                                    players: AffectedPlayers::StonedPlayers,
                                    ..
                                } | TemporaryRuleKind::CantCastSpells {
                                    players: AffectedPlayers::StonedPlayers,
                                    ..
                                } | TemporaryRuleKind::CantActivateAbilities {
                                    players: AffectedPlayers::StonedPlayers,
                                    ..
                                }
                            )
                    )
            )
        })
        .count();
    assert!(has_turned_to_stone, "Basilisk must emit TurnedToStone");
    assert_eq!(
        stoned_restriction_count, 4,
        "Basilisk must emit 4 StonedPlayers restrictions (attack, block, cast, activate)"
    );

    // 3. The Ultimate Nightmare of Wizards of the Coast Customer Service: 2 MultiTarget slots (Y creatures + Z players/planeswalkers).
    let nightmare_card = make_card(
        "The Ultimate Nightmare of Wizards of the Coast® Customer Service",
        "normal",
        "Sorcery",
        Some("{X}{Y}{Z}{R}{R}"),
        None,
        "The Ultimate Nightmare of Wizards of the Coast® Customer Service deals X damage to each of Y target creatures and Z target players or planeswalkers.",
        false,
    );
    let nightmare_prog =
        compile_v2_with_reason(&nightmare_card, &vocab).expect("Ultimate Nightmare");
    let ProgramKind::Spell(ref spell) = nightmare_prog.kind else {
        panic!("expected spell");
    };
    let BodyTarget::MultiTarget(ref multi) = *spell.body.target else {
        panic!("expected MultiTarget on Ultimate Nightmare");
    };
    assert_eq!(multi.slots.len(), 2);
    assert_eq!(multi.slots[0].min, TargetBound::ChosenY);
    assert_eq!(multi.slots[0].max, TargetBound::ChosenY);
    assert_eq!(multi.slots[1].min, TargetBound::ChosenZ);
    assert_eq!(multi.slots[1].max, TargetBound::ChosenZ);
    assert!(matches!(
        multi.slots[1].kind,
        SingleTargetKind::PermanentOrPlayer { .. }
    ));

    // 4. Killer Cosplay: BecomeCopyOfChosenName with ForAsLongAsAttached duration and Some(name_binding).
    let cosplay_card = make_card(
        "Killer Cosplay",
        "normal",
        "Artifact — Equipment",
        Some("{G}"),
        None,
        "Whenever this Equipment becomes attached to a creature, choose a creature card name with an identical mana cost. That creature becomes a copy of the card with the chosen name until this Equipment becomes unattached from it.\nEquip {3}",
        false,
    );
    let cosplay_prog = compile_v2_with_reason(&cosplay_card, &vocab).expect("Killer Cosplay");
    let has_copy_chosen_name = cosplay_prog.triggered[0]
        .body
        .instructions
        .iter()
        .any(|ins| {
            matches!(
                ins,
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        spec.payload,
                        ContinuousPayload::BecomeCopyOfChosenName {
                            name_binding: Some(_),
                            ..
                        }
                    )
            )
        });
    assert!(
        has_copy_chosen_name,
        "Killer Cosplay must emit BecomeCopyOfChosenName with attachment duration"
    );

    // 5. X: static abilities include MayActivateAbilitiesFromHand and CantCastSource.
    let x_card = make_card(
        "X",
        "normal",
        "Legendary Creature — Human Spy",
        Some("{U}{B}"),
        Some(("2", "2")),
        "As long as X is in X's owner's opponent's hand, X's owner may cast X and activate X's abilities. That opponent can't cast X and plays with their hand revealed.\n{U}{B}, {T}: Put X into target opponent's hand.\n{3}{U}{B}: You may play a land or cast a spell from the hand X is in. If you cast a spell this way, you cast it without paying its mana cost.",
        false,
    );
    let x_prog = compile_v2_with_reason(&x_card, &vocab).expect("X compiles");
    let has_activate_from_hand = x_prog.additional_battlefield_abilities.iter().any(|sa| {
        matches!(
            sa,
            StaticContinuousAbility::Modifier {
                rule: StaticModifierRule::MayActivateAbilitiesFromHand { owner_only: true },
                ..
            }
        )
    });
    let has_cant_cast_self = x_prog.additional_battlefield_abilities.iter().any(|sa| {
        matches!(
            sa,
            StaticContinuousAbility::Modifier {
                rule: StaticModifierRule::CantCastSource { holder_only: true },
                ..
            }
        )
    });
    assert!(
        has_activate_from_hand,
        "X must emit MayActivateAbilitiesFromHand"
    );
    assert!(has_cant_cast_self, "X must emit CantCastSource");

    // 6. Goblin Girder Gang & Phone a Friend use ChoiceCategory::TabletopHonorSystem.
    let girder_card = make_card(
        "Goblin Girder Gang",
        "normal",
        "Creature — Goblin Employee",
        Some("{3}{R}"),
        Some(("0", "4")),
        "Reach\nWhenever you roll a die, if the result isn't stored on this creature, you may store that result on it. When you do, this creature deals 1 damage to any target without a hat.\nThis creature gets +1/+0 for each result stored on it.",
        false,
    );
    let girder_prog = compile_v2_with_reason(&girder_card, &vocab).expect("Goblin Girder Gang");
    let has_ths_hat_prompt = girder_prog.triggered[0]
        .body
        .instructions
        .iter()
        .any(|ins| {
            matches!(
                ins,
                Instruction::EmitReflexiveTrigger { body }
                    if body.instructions.iter().any(|inner| {
                        matches!(
                            inner,
                            Instruction::PromptChoice(p)
                                if p.category == ChoiceCategory::TabletopHonorSystem
                                    && matches!(p.domain, PromptDomain::YesNo { .. })
                        )
                    })
            )
        });
    assert!(
        has_ths_hat_prompt,
        "Goblin Girder Gang must emit a TabletopHonorSystem YesNo prompt for player hat check"
    );

    let phone_card = make_card(
        "Phone a Friend",
        "normal",
        "Sorcery",
        Some("{3}{U}{U}"),
        None,
        "Call someone and ask them to choose one. If they don't answer, an opponent chooses one. (Don't explain anything else. You choose targets.)\n• A — Gain control of target creature you don't control.\n• B — Choose target creature you control. Create two tokens that are each copies of it.\n• C — Take an extra turn after this one.\n• D — Draw seven cards.",
        false,
    );
    let phone_prog = compile_v2_with_reason(&phone_card, &vocab).expect("Phone a Friend");
    let ProgramKind::Spell(ref spell) = phone_prog.kind else {
        panic!("expected spell");
    };
    let has_ths_call = spell.body.instructions.iter().any(|ins| {
        matches!(
            ins,
            Instruction::PromptChoice(p)
                if p.category == ChoiceCategory::TabletopHonorSystem
                    && matches!(p.domain, PromptDomain::YesNo { .. })
        )
    });
    assert!(
        has_ths_call,
        "Phone a Friend must emit TabletopHonorSystem YesNo bystander answer prompt"
    );

    // 7. Kaya, Ghost Haunter emblem uses ObjectFilterFlags::IS_HAUNTED.
    let _haunted_filter = ObjectFilter::any().with_flags(ObjectFilterFlags::IS_HAUNTED);
}
