//! End-to-end regression tests for Stage 3 CR bug cluster `16_aura_lki_and_selectors`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying:
//! 1. `sacrifice_aura_loses_attached_host_lki` & `sacrificed_aura_attached_host_lki_missing`
//!    (Coils of the Medusa, Crown of Ascension, Crown of Suspicion, Uneasy Alliance)
//! 2. `sacrificed_source_power_lki_returns_zero`
//!    (Syr Ginger, the Meal Ender; Rootwire Amalgam)
//! 3. `attached_host_dies_intervening_if_fails_lki`
//!    (Slayer's Plate, Endless Evil)
//! 4. `aura_selector_missing_attached_to_source`, `aura_selector_leaks_to_all_enchanted`,
//!    `enchanted_aura_selector_missing_attached_to_source`
//!    (Nissa's Zendikon, Zoetic Glyph, Nylea's Presence, Mystic Might, Vivien's Talent)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::SourceCost,
    characteristics::{CardType, KeywordAbility},
    combat::{AttackDeclaration, BlockDeclaration, CombatRules},
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    land::BasicLandType,
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

#[derive(Deserialize)]
struct FixtureVocabularySource {
    sha256: String,
    rules_revision: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyEntry {
    canonical_label: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyInput {
    source: FixtureVocabularySource,
    entries: Vec<FixtureVocabularyEntry>,
}

fn load_vocab() -> Arc<CreatureTypeVocabulary> {
    let bytes = include_bytes!("../../content/tests/fixtures/creature-vocabulary.input.json");
    let fixture: FixtureVocabularyInput =
        serde_json::from_slice(bytes).expect("parse creature vocabulary fixture");
    let members: Vec<String> = fixture
        .entries
        .into_iter()
        .map(|e| e.canonical_label)
        .collect();
    let mut sha = [0u8; 32];
    for (i, slot) in sha.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&fixture.source.sha256[i * 2..i * 2 + 2], 16).expect("hex byte");
    }
    Arc::new(
        CreatureTypeVocabulary::new(fixture.source.rules_revision, sha, members)
            .expect("construct CreatureTypeVocabulary"),
    )
}

fn compile_single(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
) -> CustomCardCompiled {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            loyalty: loyalty.map(str::to_owned),
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
}

fn compile_program(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    compile_program_full(name, mana_cost, type_line, oracle_text, pt, None)
}

fn compile_program_full(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
) -> Program {
    let compiled = compile_single(name, mana_cost, type_line, oracle_text, pt, loyalty);
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn setup_game(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "aura-lki-and-selectors-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(2016),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn bf(controller: SeatId) -> ObjectDestination {
    ObjectDestination::Battlefield { controller }
}

fn floating(player: SeatId, mana_type: ManaType, amount: i64) -> FloatingMana {
    FloatingMana {
        player,
        mana_type,
        amount: RulesInteger::from(amount),
    }
}

fn pay(entries: &[(ManaType, i64)]) -> ManaPayment {
    let spend = entries
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: RulesInteger::from(amount),
        })
        .collect();
    ManaPayment {
        spend,
        from_lots: Default::default(),
    }
}

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn card_zone(state: &GameState, card: u64) -> ObjectZone {
    let id = obj(state, card);
    state
        .execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("card {card} not found"))
        .zone()
}

fn priority_holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
}

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} by {actor:?} failed: {e:?}"))
    .into_state()
}

fn reply_decision(game: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = game.pending_decision().expect("pending decision").id();
    submit(game, actor, GameCommand::Reply { decision, choice })
}

fn resolve_all(mut game: GameState) -> GameState {
    for _ in 0..64 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.execution().window().entries().is_empty()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    game
}

fn pt_of(state: &GameState, id: ObjectId) -> (RulesInteger, RulesInteger) {
    let ev = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let ch = ev.get(id).expect("object characteristics");
    let pt = ch.power_toughness.as_ref().expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn cast_targeted(
    state: GameState,
    actor: SeatId,
    spell_card: u64,
    target: ObjectId,
    payment: &[(ManaType, i64)],
) -> GameState {
    let spell_id = obj(&state, spell_card);
    let state = submit(
        &state,
        actor,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Object(target)),
            payment: CastingPayment {
                mana: Some(pay(payment)),
                ..CastingPayment::default()
            },
        },
    );
    resolve_all(state)
}

fn murder_program() -> Program {
    compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    )
}

fn bear_program(name: &str) -> Program {
    compile_program(
        name,
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    )
}

fn wild_growth_program() -> Program {
    compile_program(
        "Wild Growth",
        Some("{G}"),
        "Enchantment — Aura",
        "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.",
        None,
    )
}

fn forest_program() -> Program {
    compile_program("Forest", None, "Basic Land — Forest", "", None)
}

fn island_program() -> Program {
    compile_program("Island", None, "Basic Land — Island", "", None)
}

// ============================================================================
// 1. Sacrificed Aura loses attached host LKI (CR 608.2h)
// ============================================================================

#[test]
fn coils_of_the_medusa_sacrifice_destroys_non_wall_blocker_via_lki() {
    let coils = compile_program(
        "Coils of the Medusa",
        Some("{1}{B}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +1/-1.\nSacrifice this Aura: Destroy all non-Wall creatures blocking enchanted creature.",
        None,
    );
    let attacker_prog = compile_program(
        "Attacker",
        Some("{2}{G}"),
        "Creature — Beast",
        "Haste",
        Some(("3", "3")),
    );
    let wall_prog = compile_program(
        "Wall of Wood",
        Some("{G}"),
        "Creature — Wall",
        "Defender",
        Some(("0", "4")),
    );
    let sac_ability_id = coils
        .activated
        .iter()
        .find(|a| a.source_cost == SourceCost::Sacrifice)
        .expect("sacrifice activated ability")
        .id;

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, coils),
            seed(2, ALICE, bf(ALICE), attacker_prog),
            seed(3, BOB, bf(BOB), bear_program("Bear")),
            seed(4, BOB, bf(BOB), wall_prog),
        ],
        vec![floating(ALICE, ManaType::Black, 2)],
    );
    let attacker_id = obj(&state, 2);
    let bear_id = obj(&state, 3);
    let wall_id = obj(&state, 4);

    let mut state = cast_targeted(state, ALICE, 1, attacker_id, &[(ManaType::Black, 2)]);
    let coils_id = obj(&state, 1);

    // Advance to Declare Attackers.
    for _ in 0..16 {
        if state.pending_decision().is_some() {
            break;
        }
        let holder = priority_holder(&state);
        state = submit(&state, holder, GameCommand::Pass);
    }
    state = reply_decision(
        &state,
        ALICE,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: attacker_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );

    // Advance to Declare Blockers.
    for _ in 0..16 {
        if state.pending_decision().is_some() {
            break;
        }
        let holder = priority_holder(&state);
        state = submit(&state, holder, GameCommand::Pass);
    }
    state = reply_decision(
        &state,
        BOB,
        DecisionReply::DeclareBlockers(vec![
            BlockDeclaration {
                blocker: bear_id,
                attacker: attacker_id,
            },
            BlockDeclaration {
                blocker: wall_id,
                attacker: attacker_id,
            },
        ]),
    );

    // Activate Coils of the Medusa's sacrifice ability during Declare Blockers.
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: coils_id,
            ability: sac_ability_id,
            payment: None,
        },
    );
    state = resolve_all(state);

    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Graveyard(ALICE),
        "Coils of the Medusa should be in Alice's graveyard after being sacrificed"
    );
    assert_eq!(
        card_zone(&state, 3),
        ObjectZone::Graveyard(BOB),
        "Non-Wall blocker (Bear) must be destroyed via attached-host LKI (CR 608.2h)"
    );
    assert_eq!(
        card_zone(&state, 4),
        ObjectZone::Battlefield,
        "Wall blocker must survive Coils of the Medusa"
    );
}

#[test]
fn crown_of_suspicion_and_crown_of_ascension_buff_host_and_type_sharers_after_sacrifice() {
    let crown_suspicion = compile_program(
        "Crown of Suspicion",
        Some("{1}{B}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +2/-1.\nSacrifice this Aura: Enchanted creature and other creatures that share a creature type with it get +2/-1 until end of turn.",
        None,
    );
    let crown_ascension = compile_program(
        "Crown of Ascension",
        Some("{1}{U}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature has flying.\nSacrifice this Aura: Enchanted creature and other creatures that share a creature type with it gain flying until end of turn.",
        None,
    );
    let susp_sac = crown_suspicion
        .activated
        .iter()
        .find(|a| a.source_cost == SourceCost::Sacrifice)
        .expect("Crown of Suspicion sacrifice ability")
        .id;
    let asc_sac = crown_ascension
        .activated
        .iter()
        .find(|a| a.source_cost == SourceCost::Sacrifice)
        .expect("Crown of Ascension sacrifice ability")
        .id;
    let elf_prog = compile_program("Elf", Some("{G}"), "Creature — Elf", "", Some(("2", "3")));
    let goblin_prog = compile_program(
        "Goblin",
        Some("{R}"),
        "Creature — Goblin",
        "",
        Some(("2", "3")),
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, crown_suspicion),
            seed(2, ALICE, ObjectDestination::Hand, crown_ascension),
            seed(3, ALICE, bf(ALICE), elf_prog.clone()),
            seed(4, ALICE, bf(ALICE), elf_prog),
            seed(5, ALICE, bf(ALICE), goblin_prog),
        ],
        vec![
            floating(ALICE, ManaType::Black, 2),
            floating(ALICE, ManaType::Blue, 2),
        ],
    );
    let elf1 = obj(&state, 3);
    let elf2 = obj(&state, 4);
    let goblin = obj(&state, 5);

    let state = cast_targeted(state, ALICE, 1, elf1, &[(ManaType::Black, 2)]);
    let state = cast_targeted(state, ALICE, 2, elf1, &[(ManaType::Blue, 2)]);
    let susp_id = obj(&state, 1);
    let asc_id = obj(&state, 2);

    // Sacrifice Crown of Suspicion.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: susp_id,
            ability: susp_sac,
            payment: None,
        },
    );
    let state = resolve_all(state);

    // Sacrifice Crown of Ascension.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: asc_id,
            ability: asc_sac,
            payment: None,
        },
    );
    let state = resolve_all(state);

    assert_eq!(
        pt_of(&state, elf1),
        (RulesInteger::from(4), RulesInteger::from(2)),
        "Enchanted Elf1 must get +2/-1 until EOT"
    );
    assert_eq!(
        pt_of(&state, elf2),
        (RulesInteger::from(4), RulesInteger::from(2)),
        "Other Elf2 sharing creature type must get +2/-1 until EOT"
    );
    assert_eq!(
        pt_of(&state, goblin),
        (RulesInteger::from(2), RulesInteger::from(3)),
        "Goblin not sharing Elf type must remain 2/3"
    );

    let ev = state.execution().evaluated_characteristics().expect("eval");
    assert!(
        ev.get(elf1)
            .expect("elf1")
            .has_keyword(KeywordAbility::Flying),
        "Enchanted Elf1 must gain flying until EOT"
    );
    assert!(
        ev.get(elf2)
            .expect("elf2")
            .has_keyword(KeywordAbility::Flying),
        "Other Elf2 sharing creature type must gain flying until EOT"
    );
    assert!(
        !ev.get(goblin)
            .expect("goblin")
            .has_keyword(KeywordAbility::Flying),
        "Goblin must not gain flying"
    );
}

#[test]
fn uneasy_alliance_sacrifice_exiles_enchanted_creature_via_lki() {
    let uneasy = compile_program(
        "Uneasy Alliance",
        Some("{1}{W}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature can't attack or block.\n{5}, Sacrifice this Aura: Exile enchanted creature. Create a 1/1 black Ninja creature token.",
        None,
    );
    let sac_ability_id = uneasy
        .activated
        .iter()
        .find(|a| a.source_cost == SourceCost::Sacrifice)
        .expect("Uneasy Alliance sacrifice ability")
        .id;

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, uneasy),
            seed(2, BOB, bf(BOB), bear_program("Bear")),
        ],
        vec![floating(ALICE, ManaType::White, 7)],
    );
    let bear_id = obj(&state, 2);
    let state = cast_targeted(state, ALICE, 1, bear_id, &[(ManaType::White, 2)]);
    let aura_id = obj(&state, 1);

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: aura_id,
            ability: sac_ability_id,
            payment: Some(pay(&[(ManaType::White, 5)])),
        },
    );
    let state = resolve_all(state);

    assert_eq!(card_zone(&state, 1), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        card_zone(&state, 2),
        ObjectZone::Exile,
        "Enchanted Bear must be exiled via LKI after Uneasy Alliance is sacrificed"
    );
    let vocab = load_vocab();
    let ninja = vocab.resolve_label("Ninja").expect("Ninja creature type");
    let ev = state.execution().evaluated_characteristics().expect("eval");
    let ninjas = ev
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && o.is_creature()
                && o.current_creature_subtypes.contains(&ninja)
        })
        .count();
    assert_eq!(ninjas, 1, "Alice must also create the 1/1 Ninja token");
}

// ============================================================================
// 2. Sacrificed source power LKI returns zero (CR 608.2h / 113.7a)
// ============================================================================

#[test]
fn syr_ginger_sacrifice_gains_life_equal_to_last_known_power() {
    let syr_ginger = compile_program(
        "Syr Ginger, the Meal Ender",
        Some("{2}"),
        "Legendary Artifact Creature — Food Knight",
        "Trample, hexproof from planeswalkers\nSyr Ginger has haste as long as an opponent controls a planeswalker.\nWhenever another artifact you control is put into a graveyard from the battlefield, put a +1/+1 counter on Syr Ginger and scry 1.\n{2}, {T}, Sacrifice Syr Ginger: You gain life equal to its power.",
        Some(("3", "1")),
    );
    let lord = compile_program(
        "Anthem",
        Some("{1}{W}"),
        "Enchantment",
        "Creatures you control get +1/+1.",
        None,
    );
    let fervor = compile_program(
        "Fervor",
        Some("{2}{R}"),
        "Enchantment",
        "Creatures you control have haste.",
        None,
    );
    let sac_ability_id = syr_ginger
        .activated
        .iter()
        .find(|a| a.source_cost == SourceCost::TapSacrifice)
        .expect("Syr Ginger TapSacrifice ability")
        .id;

    let state = setup_game(
        vec![
            seed(1, ALICE, bf(ALICE), syr_ginger),
            seed(2, ALICE, bf(ALICE), lord),
            seed(3, ALICE, bf(ALICE), fervor),
        ],
        vec![floating(ALICE, ManaType::Colourless, 2)],
    );
    let ginger_id = obj(&state, 1);
    assert_eq!(
        pt_of(&state, ginger_id),
        (RulesInteger::from(4), RulesInteger::from(2)),
        "Syr Ginger should be 4/2 with Anthem"
    );

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: ginger_id,
            ability: sac_ability_id,
            payment: Some(pay(&[(ManaType::Colourless, 2)])),
        },
    );
    let state = resolve_all(state);

    assert_eq!(card_zone(&state, 1), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        state.execution().life_total(ALICE),
        Some(&RulesInteger::from(24)),
        "Sacrificing 4-power Syr Ginger must gain 4 life (20 -> 24) via LKI"
    );
}

#[test]
fn rootwire_amalgam_sacrifice_creates_golem_with_three_times_lki_power() {
    let amalgam = compile_program(
        "Rootwire Amalgam",
        Some("{5}"),
        "Artifact Creature — Golem",
        "Prototype {1}{G} — 2/3\n{3}{G}{G}, Sacrifice this creature: Create an X/X colorless Golem artifact creature token, where X is three times this creature's power. It gains haste until end of turn. Activate only as a sorcery.",
        Some(("5", "5")),
    );
    let sac_ability_id = amalgam
        .activated
        .iter()
        .find(|a| a.source_cost == SourceCost::Sacrifice)
        .expect("Rootwire Amalgam Sacrifice ability")
        .id;

    let state = setup_game(
        vec![seed(1, ALICE, bf(ALICE), amalgam)],
        vec![floating(ALICE, ManaType::Green, 5)],
    );
    let amalgam_id = obj(&state, 1);
    assert_eq!(
        pt_of(&state, amalgam_id),
        (RulesInteger::from(5), RulesInteger::from(5))
    );

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: amalgam_id,
            ability: sac_ability_id,
            payment: Some(pay(&[(ManaType::Green, 5)])),
        },
    );
    let state = resolve_all(state);

    assert_eq!(card_zone(&state, 1), ObjectZone::Graveyard(ALICE));
    let vocab = load_vocab();
    let golem_type = vocab.resolve_label("Golem").expect("Golem creature type");
    let ev = state.execution().evaluated_characteristics().expect("eval");
    let golem = ev
        .objects
        .values()
        .find(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && o.is_creature()
                && o.current_creature_subtypes.contains(&golem_type)
        })
        .expect("15/15 Golem token must survive on the battlefield");
    let pt = golem.power_toughness.as_ref().expect("golem P/T");
    assert_eq!(
        (pt.derived.power.clone(), pt.derived.toughness.clone()),
        (RulesInteger::from(15), RulesInteger::from(15)),
        "Golem token must be 15/15 (3x LKI power 5)"
    );
    assert!(
        golem.has_keyword(KeywordAbility::Haste),
        "Golem token must gain haste until end of turn"
    );
}

// ============================================================================
// 3. Attached host dies intervening-if fails LKI (CR 603.10a)
// ============================================================================

#[test]
fn slayers_plate_triggers_when_equipped_human_dies_and_not_for_non_human() {
    let plate = compile_program(
        "Slayer's Plate",
        Some("{3}"),
        "Artifact — Equipment",
        "Equipped creature gets +4/+2.\nWhenever equipped creature dies, if it was a Human, create a 1/1 white Spirit creature token with flying.\nEquip {3}",
        None,
    );
    let equip_id = plate.activated.first().expect("Equip ability").id;
    let human_prog = compile_program(
        "Townfolk",
        Some("{W}"),
        "Creature — Human",
        "",
        Some(("1", "1")),
    );

    // Positive case: equipped Human dies -> creates 1/1 flying Spirit token.
    let state = setup_game(
        vec![
            seed(1, ALICE, bf(ALICE), plate.clone()),
            seed(2, ALICE, bf(ALICE), human_prog),
            seed(3, ALICE, ObjectDestination::Hand, murder_program()),
        ],
        vec![
            floating(ALICE, ManaType::Colourless, 3),
            floating(ALICE, ManaType::Black, 3),
        ],
    );
    let plate_id = obj(&state, 1);
    let human_id = obj(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: plate_id,
            ability: equip_id,
            target: TargetRef::Object(human_id),
            payment: Some(pay(&[(ManaType::Colourless, 3)])),
        },
    );
    let state = resolve_all(state);
    let state = cast_targeted(state, ALICE, 3, human_id, &[(ManaType::Black, 3)]);

    let vocab = load_vocab();
    let spirit_type = vocab.resolve_label("Spirit").expect("Spirit creature type");
    let ev = state.execution().evaluated_characteristics().expect("eval");
    let spirits: Vec<_> = ev
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && o.is_creature()
                && o.current_creature_subtypes.contains(&spirit_type)
        })
        .collect();
    assert_eq!(
        spirits.len(),
        1,
        "Slayer's Plate must create a 1/1 flying Spirit token when equipped Human dies"
    );
    assert!(spirits[0].has_keyword(KeywordAbility::Flying));

    // Negative case: equipped Bear (non-Human) dies -> 0 tokens.
    let state = setup_game(
        vec![
            seed(1, ALICE, bf(ALICE), plate),
            seed(2, ALICE, bf(ALICE), bear_program("Bear")),
            seed(3, ALICE, ObjectDestination::Hand, murder_program()),
        ],
        vec![
            floating(ALICE, ManaType::Colourless, 3),
            floating(ALICE, ManaType::Black, 3),
        ],
    );
    let plate_id = obj(&state, 1);
    let bear_id = obj(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: plate_id,
            ability: equip_id,
            target: TargetRef::Object(bear_id),
            payment: Some(pay(&[(ManaType::Colourless, 3)])),
        },
    );
    let state = resolve_all(state);
    let state = cast_targeted(state, ALICE, 3, bear_id, &[(ManaType::Black, 3)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    let spirits = ev
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && o.is_creature()
                && o.current_creature_subtypes.contains(&spirit_type)
        })
        .count();
    assert_eq!(
        spirits, 0,
        "Slayer's Plate must NOT trigger when equipped non-Human dies"
    );
}

#[test]
fn endless_evil_returns_to_hand_when_enchanted_horror_dies_and_not_for_non_horror() {
    let endless_evil = compile_program(
        "Endless Evil",
        Some("{2}{U}"),
        "Enchantment — Aura",
        "Enchant creature you control\nAt the beginning of your upkeep, create a token that's a copy of enchanted creature, except the token is 1/1.\nWhen enchanted creature dies, if it was a Horror, return this card to its owner's hand.",
        None,
    );
    let horror_prog = compile_program(
        "Spooky Horror",
        Some("{1}{B}"),
        "Creature — Horror",
        "",
        Some(("2", "2")),
    );

    // Positive case: enchanted Horror dies -> Endless Evil returns to Alice's hand.
    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, endless_evil.clone()),
            seed(2, ALICE, bf(ALICE), horror_prog),
            seed(3, ALICE, ObjectDestination::Hand, murder_program()),
        ],
        vec![
            floating(ALICE, ManaType::Blue, 3),
            floating(ALICE, ManaType::Black, 3),
        ],
    );
    let horror_id = obj(&state, 2);
    let state = cast_targeted(state, ALICE, 1, horror_id, &[(ManaType::Blue, 3)]);
    let state = cast_targeted(state, ALICE, 3, horror_id, &[(ManaType::Black, 3)]);

    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Hand(ALICE),
        "Endless Evil must return to its owner's hand when enchanted Horror dies"
    );

    // Negative case: enchanted Bear (non-Horror) dies -> Endless Evil stays in graveyard.
    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, endless_evil),
            seed(2, ALICE, bf(ALICE), bear_program("Bear")),
            seed(3, ALICE, ObjectDestination::Hand, murder_program()),
        ],
        vec![
            floating(ALICE, ManaType::Blue, 3),
            floating(ALICE, ManaType::Black, 3),
        ],
    );
    let bear_id = obj(&state, 2);
    let state = cast_targeted(state, ALICE, 1, bear_id, &[(ManaType::Blue, 3)]);
    let state = cast_targeted(state, ALICE, 3, bear_id, &[(ManaType::Black, 3)]);

    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Graveyard(ALICE),
        "Endless Evil must stay in graveyard when enchanted non-Horror dies"
    );
}

// ============================================================================
// 4. Aura selectors must scope to attached_to_source / AttachedHost only
// ============================================================================

#[test]
fn nissas_zendikon_animates_and_returns_only_its_own_enchanted_land() {
    let zendikon = compile_program(
        "Nissa's Zendikon",
        Some("{3}{G}"),
        "Enchantment — Aura",
        "Enchant land\nEnchanted land is a 4/4 Elemental creature with reach and haste. It's still a land.\nWhen enchanted land dies, return that card to its owner's hand.",
        None,
    );
    let stone_rain = compile_program(
        "Stone Rain",
        Some("{2}{R}"),
        "Sorcery",
        "Destroy target land.",
        None,
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, zendikon),
            seed(2, ALICE, ObjectDestination::Hand, wild_growth_program()),
            seed(3, ALICE, bf(ALICE), forest_program()),
            seed(4, ALICE, bf(ALICE), forest_program()),
            seed(5, ALICE, ObjectDestination::Hand, stone_rain.clone()),
            seed(6, ALICE, ObjectDestination::Hand, stone_rain),
        ],
        vec![
            floating(ALICE, ManaType::Green, 5),
            floating(ALICE, ManaType::Red, 6),
        ],
    );
    let forest1 = obj(&state, 3);
    let forest2 = obj(&state, 4);
    let state = cast_targeted(state, ALICE, 1, forest1, &[(ManaType::Green, 4)]);
    let state = cast_targeted(state, ALICE, 2, forest2, &[(ManaType::Green, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    let f1 = ev.get(forest1).expect("forest1");
    let f2 = ev.get(forest2).expect("forest2");
    assert!(
        f1.is_creature(),
        "Forest1 enchanted by Nissa's Zendikon must be a creature"
    );
    assert_eq!(
        pt_of(&state, forest1),
        (RulesInteger::from(4), RulesInteger::from(4))
    );
    assert!(f1.has_keyword(KeywordAbility::Reach));
    assert!(f1.has_keyword(KeywordAbility::Haste));
    assert!(
        !f2.is_creature(),
        "Forest2 enchanted by Wild Growth must NOT be animated by Nissa's Zendikon"
    );

    // Destroy Forest2 (enchanted by Wild Growth): Nissa's Zendikon must NOT return it.
    let state = cast_targeted(state, ALICE, 5, forest2, &[(ManaType::Red, 3)]);
    assert_eq!(
        card_zone(&state, 4),
        ObjectZone::Graveyard(ALICE),
        "Forest2 must stay in graveyard when destroyed (not enchanted by Nissa's Zendikon)"
    );

    // Destroy Forest1 (enchanted by Nissa's Zendikon): must return to Alice's hand.
    let state = cast_targeted(state, ALICE, 6, forest1, &[(ManaType::Red, 3)]);
    assert_eq!(
        card_zone(&state, 3),
        ObjectZone::Hand(ALICE),
        "Forest1 must return to Alice's hand when it dies while enchanted by Nissa's Zendikon"
    );
}

#[test]
fn zoetic_glyph_animates_only_its_own_enchanted_artifact() {
    let zoetic = compile_program(
        "Zoetic Glyph",
        Some("{2}{U}"),
        "Enchantment — Aura",
        "Enchant artifact\nEnchanted artifact is a Golem creature with base power and toughness 5/4 in addition to its other types.\nWhen this Aura is put into a graveyard from the battlefield, discover 3.",
        None,
    );
    let other_art_aura = compile_program(
        "Artifact Ward",
        Some("{U}"),
        "Enchantment — Aura",
        "Enchant artifact\nEnchanted artifact has hexproof.",
        None,
    );
    let relic = compile_program("Relic", Some("{1}"), "Artifact", "", None);

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, zoetic),
            seed(2, ALICE, ObjectDestination::Hand, other_art_aura),
            seed(3, ALICE, bf(ALICE), relic.clone()),
            seed(4, ALICE, bf(ALICE), relic),
        ],
        vec![floating(ALICE, ManaType::Blue, 4)],
    );
    let art1 = obj(&state, 3);
    let art2 = obj(&state, 4);
    let state = cast_targeted(state, ALICE, 1, art1, &[(ManaType::Blue, 3)]);
    let state = cast_targeted(state, ALICE, 2, art2, &[(ManaType::Blue, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    assert!(ev.get(art1).expect("art1").is_creature());
    assert_eq!(
        pt_of(&state, art1),
        (RulesInteger::from(5), RulesInteger::from(4))
    );
    assert!(
        !ev.get(art2).expect("art2").is_creature(),
        "Artifact2 enchanted by a different Aura must NOT be animated by Zoetic Glyph"
    );
}

#[test]
fn nyleas_presence_and_mystic_might_only_affect_their_own_enchanted_land() {
    let nyleas_presence = compile_program(
        "Nylea's Presence",
        Some("{1}{G}"),
        "Enchantment — Aura",
        "Enchant land\nWhen this Aura enters, draw a card.\nEnchanted land is every basic land type in addition to its other types.",
        None,
    );
    let mystic_might = compile_program(
        "Mystic Might",
        Some("{U}"),
        "Enchantment — Aura",
        "Enchant land you control\nCumulative upkeep {1}\nEnchanted land has \"{T}: Target creature gets +2/+2 until end of turn.\"",
        None,
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, nyleas_presence),
            seed(2, ALICE, ObjectDestination::Hand, mystic_might),
            seed(3, ALICE, ObjectDestination::Hand, wild_growth_program()),
            seed(4, ALICE, bf(ALICE), island_program()),
            seed(5, ALICE, bf(ALICE), island_program()),
            seed(6, ALICE, bf(ALICE), island_program()),
            seed(7, ALICE, ObjectDestination::LibraryTop, forest_program()),
        ],
        vec![
            floating(ALICE, ManaType::Green, 3),
            floating(ALICE, ManaType::Blue, 1),
        ],
    );
    let land1 = obj(&state, 4);
    let land2 = obj(&state, 5);
    let land3 = obj(&state, 6);
    let state = cast_targeted(state, ALICE, 1, land1, &[(ManaType::Green, 2)]);
    let state = cast_targeted(state, ALICE, 2, land2, &[(ManaType::Blue, 1)]);
    let state = cast_targeted(state, ALICE, 3, land3, &[(ManaType::Green, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    let l1 = ev.get(land1).expect("land1");
    let l2 = ev.get(land2).expect("land2");
    let l3 = ev.get(land3).expect("land3");

    let l1_basics: std::collections::BTreeSet<BasicLandType> = l1
        .current_land_subtypes
        .iter()
        .filter_map(|lt| lt.basic())
        .collect();
    let l3_basics: std::collections::BTreeSet<BasicLandType> = l3
        .current_land_subtypes
        .iter()
        .filter_map(|lt| lt.basic())
        .collect();

    for st in [
        BasicLandType::Plains,
        BasicLandType::Island,
        BasicLandType::Swamp,
        BasicLandType::Mountain,
        BasicLandType::Forest,
    ] {
        assert!(
            l1_basics.contains(&st),
            "Land1 enchanted by Nylea's Presence must have {st:?}"
        );
    }
    assert_eq!(
        l3_basics,
        [BasicLandType::Island].into_iter().collect(),
        "Land3 enchanted by Wild Growth must NOT gain basic land types from Nylea's Presence"
    );

    assert_eq!(
        l2.granted_activated.len(),
        1,
        "Land2 enchanted by Mystic Might must receive its granted activated ability"
    );
    assert_eq!(
        l3.granted_activated.len(),
        0,
        "Land3 enchanted by Wild Growth must NOT receive Mystic Might's granted activated ability"
    );
}

#[test]
fn viviens_talent_grants_loyalty_ability_and_counters_only_to_its_enchanted_planeswalker() {
    let viviens_talent = compile_program(
        "Vivien's Talent",
        Some("{3}{G}{G}"),
        "Enchantment — Aura",
        "Enchant planeswalker\nEnchanted planeswalker has \"[+1]: Look at the top five cards of your library. You may reveal a creature card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.\"\nWhenever a nontoken creature enters under your control, put a loyalty counter on enchanted planeswalker.",
        None,
    );
    let other_pw_aura = compile_program(
        "Walker Ward",
        Some("{W}"),
        "Enchantment — Aura",
        "Enchant planeswalker\nEnchanted planeswalker has hexproof.",
        None,
    );
    let pw1_prog = compile_program_full(
        "Vivien One",
        Some("{2}{G}"),
        "Legendary Planeswalker — Vivien",
        "",
        None,
        Some("3"),
    );
    let pw2_prog = compile_program_full(
        "Vivien Two",
        Some("{2}{G}"),
        "Legendary Planeswalker — Garruk",
        "",
        None,
        Some("3"),
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, viviens_talent),
            seed(2, ALICE, ObjectDestination::Hand, other_pw_aura),
            seed(3, ALICE, ObjectDestination::Hand, pw1_prog),
            seed(4, ALICE, ObjectDestination::Hand, pw2_prog),
            seed(5, ALICE, ObjectDestination::Hand, bear_program("Bear")),
        ],
        vec![
            floating(ALICE, ManaType::Green, 13),
            floating(ALICE, ManaType::White, 1),
        ],
    );
    let pw1_hand = obj(&state, 3);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: pw1_hand,
            payment: Some(pay(&[(ManaType::Green, 3)])),
        },
    );
    let state = resolve_all(state);
    let pw2_hand = obj(&state, 4);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: pw2_hand,
            payment: Some(pay(&[(ManaType::Green, 3)])),
        },
    );
    let state = resolve_all(state);
    let pw1 = obj(&state, 3);
    let pw2 = obj(&state, 4);
    let state = cast_targeted(state, ALICE, 1, pw1, &[(ManaType::Green, 5)]);
    let state = cast_targeted(state, ALICE, 2, pw2, &[(ManaType::White, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    assert!(ev.get(pw1).expect("pw1").has_type(CardType::Planeswalker));
    assert_eq!(
        ev.get(pw1).expect("pw1").granted_activated.len(),
        1,
        "PW1 enchanted by Vivien's Talent must receive the [+1] loyalty ability"
    );
    assert_eq!(
        ev.get(pw2).expect("pw2").granted_activated.len(),
        0,
        "PW2 enchanted by a different Aura must NOT receive Vivien's Talent's [+1] ability"
    );

    // Cast a nontoken creature under Alice's control -> only PW1 gets a loyalty counter.
    let bear_card_id = obj(&state, 5);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: bear_card_id,
            payment: Some(pay(&[(ManaType::Green, 2)])),
        },
    );
    let state = resolve_all(state);

    assert_eq!(
        state
            .execution()
            .counters_of_kind(pw1, CounterKind::Loyalty),
        RulesInteger::from(4),
        "PW1 enchanted by Vivien's Talent must go from 3 -> 4 loyalty counters"
    );
    assert_eq!(
        state
            .execution()
            .counters_of_kind(pw2, CounterKind::Loyalty),
        RulesInteger::from(3),
        "PW2 enchanted by a different Aura must stay at 3 loyalty counters"
    );
}

#[test]
fn phantasmal_terrain_changes_only_its_own_enchanted_land_type() {
    let phantasmal_terrain = compile_program(
        "Phantasmal Terrain",
        Some("{U}{U}"),
        "Enchantment — Aura",
        "Enchant land\nAs this Aura enters, choose a basic land type.\nEnchanted land is the chosen type.",
        None,
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, phantasmal_terrain),
            seed(2, ALICE, ObjectDestination::Hand, wild_growth_program()),
            seed(3, ALICE, bf(ALICE), forest_program()),
            seed(4, ALICE, bf(ALICE), forest_program()),
        ],
        vec![
            floating(ALICE, ManaType::Blue, 2),
            floating(ALICE, ManaType::Green, 1),
        ],
    );
    let forest1 = obj(&state, 3);
    let forest2 = obj(&state, 4);
    let state = cast_targeted(state, ALICE, 1, forest1, &[(ManaType::Blue, 2)]);
    let state = reply_decision(
        &state,
        ALICE,
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::OptionIndex(1)),
    );
    let state = resolve_all(state);
    let state = cast_targeted(state, ALICE, 2, forest2, &[(ManaType::Green, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    let l1_basics: std::collections::BTreeSet<BasicLandType> = ev
        .get(forest1)
        .expect("forest1")
        .current_land_subtypes
        .iter()
        .filter_map(|lt| lt.basic())
        .collect();
    let l2_basics: std::collections::BTreeSet<BasicLandType> = ev
        .get(forest2)
        .expect("forest2")
        .current_land_subtypes
        .iter()
        .filter_map(|lt| lt.basic())
        .collect();

    assert_eq!(
        l1_basics,
        [BasicLandType::Island].into_iter().collect(),
        "Forest1 enchanted by Phantasmal Terrain (Island) must become an Island"
    );
    assert_eq!(
        l2_basics,
        [BasicLandType::Forest].into_iter().collect(),
        "Forest2 enchanted by Wild Growth must remain a Forest (not turned into Island)"
    );
}
