//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `25_wave3_batch_06`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `conditional_self_flash_lowered_as_battlefield_global_flash` (Bard's Company, Illusion Spinners)
//! 2. `counter_ability_mode_targets_any_stack_entry` (Sublime Epiphany, Brokers Confluence)
//! 3. `dealt_damage_trigger_subject_returns_none` (Hungering Hydra, Deep-Slumber Titan)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{CastPermissionRule, StaticContinuousAbility},
    combat::CombatRules,
    effects::{Program, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{BodyTarget, ProgramKind, StackTargetKind},
    setup::GameSeed,
    shuffle::EntropyTape,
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
            loyalty: None,
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread")
}

fn compile_program(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    let compiled = compile_single(name, mana_cost, type_line, oracle_text, pt);
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn start_game(active: SeatId, cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-06-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let floating: Vec<FloatingMana> = mana
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        active,
        cards,
        battlefield_order,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(9306),
        context,
        seed,
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn pay_mana_payment(spends: &[(ManaType, i64)]) -> ManaPayment {
    let items: Vec<ManaSpend> = spends
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: amount.into(),
        })
        .collect();
    ManaPayment {
        spend: items,
        from_lots: std::collections::BTreeMap::new(),
    }
}

fn pay_casting(spends: &[(ManaType, i64)]) -> CastingPayment {
    CastingPayment {
        mana: Some(pay_mana_payment(spends)),
        ..CastingPayment::default()
    }
}

fn object_id(g: &GameState, card: u64) -> ObjectId {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.id())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn card_zone(g: &GameState, card: u64) -> ObjectZone {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.zone())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn is_tapped(g: &GameState, id: ObjectId) -> bool {
    g.execution()
        .window()
        .cards()
        .get(id)
        .and_then(|c| c.tapped())
        .unwrap_or(false)
}

fn pt_of(
    g: &GameState,
    id: ObjectId,
) -> (
    spellwake_contracts::RulesInteger,
    spellwake_contracts::RulesInteger,
) {
    let ev = g.execution().evaluated_characteristics().expect("eval");
    let ch = ev.get(id).expect("object characteristics");
    let pt = ch.power_toughness.as_ref().expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn try_submit(
    state: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        })
        .map(|t| t.into_state())
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_submit(state, actor, command.clone()).unwrap_or_else(|err| {
        panic!(
            "command {command:?} by {actor:?} failed: {err:?} (turn={:?}, phase={:?})",
            state.turn().map(|t| t.position()),
            state.execution().window().phase()
        )
    })
}

fn pass(state: &GameState) -> GameState {
    let actor = match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority window, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    };
    submit(state, actor, GameCommand::Pass)
}

fn pass_until_idle(mut g: GameState) -> GameState {
    for _ in 0..40 {
        if g.pending_decision().is_some() {
            break;
        }
        if g.execution().window().entries().is_empty() {
            break;
        }
        g = pass(&g);
    }
    g
}

fn has_battlefield_global_flash(program: &Program) -> bool {
    program.continuous.as_deref().into_iter().any(|ab| {
        matches!(
            ab,
            StaticContinuousAbility::CastPermission {
                permission: CastPermissionRule::Flash { .. },
                ..
            }
        )
    })
}

// ---------------------------------------------------------------------------
// Tag 1: conditional_self_flash_lowered_as_battlefield_global_flash
// ---------------------------------------------------------------------------

#[test]
fn bards_company_conditional_self_flash_not_global_flash() {
    let bards_company = compile_program(
        "Bard's Company",
        Some("{2}{W}"),
        "Creature — Human Bard",
        "You may cast this spell as though it had flash if you control a Human.",
        Some(("2", "2")),
    );
    let human = compile_program(
        "Savannah Lions",
        Some("{W}"),
        "Creature — Human",
        "",
        Some(("2", "1")),
    );
    let divination = compile_program(
        "Divination",
        Some("{2}{U}"),
        "Sorcery",
        "Draw two cards.",
        None,
    );

    assert!(
        bards_company.conditional_flash.is_some(),
        "Bard's Company must lower conditional_flash"
    );
    assert!(
        !has_battlefield_global_flash(&bards_company),
        "Bard's Company must NOT lower as a battlefield global flash static ability"
    );

    // 1. Without controlling a Human on Bob's turn, Alice CANNOT cast Bard's Company.
    let mut g_no_human = start_game(
        BOB,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: bards_company.clone(),
        }],
        &[(ALICE, ManaType::White, 3)],
    );
    g_no_human = pass(&g_no_human); // Bob passes priority to Alice
    let bard_hand = object_id(&g_no_human, 1);
    let err = try_submit(
        &g_no_human,
        ALICE,
        GameCommand::CastWithResources {
            spell: bard_hand,
            target: None,
            payment: pay_casting(&[(ManaType::White, 3)]),
        },
    )
    .expect_err("Bard's Company must be rejected on opponent's turn without a Human");
    assert!(
        format!("{err:?}").contains("Timing"),
        "expected Timing error without a Human, got {err:?}"
    );

    // 2. While controlling a Human on Bob's turn, Alice CAN cast Bard's Company with flash,
    //    AND once Bard's Company is on the battlefield, Alice STILL CANNOT cast Divination on Bob's turn.
    let mut g = start_game(
        BOB,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bards_company,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: human,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: divination,
            },
        ],
        &[(ALICE, ManaType::White, 3), (ALICE, ManaType::Blue, 3)],
    );
    g = pass(&g); // Bob passes priority to Alice
    let bard_hand = object_id(&g, 1);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: bard_hand,
            target: None,
            payment: pay_casting(&[(ManaType::White, 3)]),
        },
    );
    g = pass_until_idle(g);
    assert_eq!(
        card_zone(&g, 1),
        ObjectZone::Battlefield,
        "Bard's Company must resolve onto the battlefield"
    );

    // Bob has priority again in Bob's PrecombatMain; Bob passes to Alice.
    g = pass(&g);
    let div_hand = object_id(&g, 3);
    let div_err = try_submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: div_hand,
            target: None,
            payment: pay_casting(&[(ManaType::Blue, 3)]),
        },
    )
    .expect_err("Bard's Company on the battlefield must NOT grant flash to Divination");
    assert!(
        format!("{div_err:?}").contains("Timing"),
        "expected Timing error for Divination, got {div_err:?}"
    );
}

#[test]
fn illusion_spinners_conditional_self_flash_not_global_flash() {
    let illusion_spinners = compile_program(
        "Illusion Spinners",
        Some("{2}{U}"),
        "Creature — Faerie Wizard",
        "You may cast this spell as though it had flash as long as you control a Faerie.\nFlying",
        Some(("2", "2")),
    );
    let faerie = compile_program(
        "Cloud of Faeries",
        Some("{1}{U}"),
        "Creature — Faerie",
        "Flying",
        Some(("1", "1")),
    );
    let divination = compile_program(
        "Divination",
        Some("{2}{U}"),
        "Sorcery",
        "Draw two cards.",
        None,
    );

    assert!(
        illusion_spinners.conditional_flash.is_some(),
        "Illusion Spinners must lower conditional_flash"
    );
    assert!(
        !has_battlefield_global_flash(&illusion_spinners),
        "Illusion Spinners must NOT lower as a battlefield global flash static ability"
    );

    // 1. Without a Faerie on Bob's turn, Alice CANNOT cast Illusion Spinners.
    let mut g_no_faerie = start_game(
        BOB,
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: illusion_spinners.clone(),
        }],
        &[(ALICE, ManaType::Blue, 3)],
    );
    g_no_faerie = pass(&g_no_faerie);
    let spinners_hand = object_id(&g_no_faerie, 10);
    assert!(
        try_submit(
            &g_no_faerie,
            ALICE,
            GameCommand::CastWithResources {
                spell: spinners_hand,
                target: None,
                payment: pay_casting(&[(ManaType::Blue, 3)]),
            },
        )
        .is_err(),
        "Illusion Spinners must be rejected on opponent's turn without a Faerie"
    );

    // 2. With a Faerie on Bob's turn, Alice CAN cast Illusion Spinners,
    //    and once on the battlefield it does NOT grant flash to Divination.
    let mut g = start_game(
        BOB,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: illusion_spinners,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: faerie,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: divination,
            },
        ],
        &[(ALICE, ManaType::Blue, 6)],
    );
    g = pass(&g);
    let spinners_hand = object_id(&g, 10);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: spinners_hand,
            target: None,
            payment: pay_casting(&[(ManaType::Blue, 3)]),
        },
    );
    g = pass_until_idle(g);
    assert_eq!(
        card_zone(&g, 10),
        ObjectZone::Battlefield,
        "Illusion Spinners must resolve onto the battlefield"
    );

    g = pass(&g);
    let div_hand = object_id(&g, 12);
    assert!(
        try_submit(
            &g,
            ALICE,
            GameCommand::CastWithResources {
                spell: div_hand,
                target: None,
                payment: pay_casting(&[(ManaType::Blue, 3)]),
            },
        )
        .is_err(),
        "Illusion Spinners on the battlefield must NOT grant flash to Divination"
    );
}

// ---------------------------------------------------------------------------
// Tag 2: counter_ability_mode_targets_any_stack_entry
// ---------------------------------------------------------------------------

#[test]
fn sublime_epiphany_counter_ability_mode_rejects_spell_and_counters_ability() {
    let sublime = compile_program(
        "Sublime Epiphany",
        Some("{4}{U}{U}"),
        "Instant",
        "Choose one or more —\n• Counter target spell.\n• Counter target activated or triggered ability.\n• Return target nonland permanent to its owner's hand.\n• Create a token that's a copy of target creature you control.\n• Target player draws a card.",
        None,
    );
    let bears = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let archivist = compile_program(
        "Archivist",
        Some("{2}{U}{U}"),
        "Creature — Human Wizard",
        "Haste\n{T}: Draw a card.",
        Some(("1", "1")),
    );
    let archivist_ab = archivist
        .activated
        .first()
        .expect("Archivist has activated ability")
        .id;
    let island = compile_program("Island", None, "Basic Land — Island", "", None);

    // IR assertion: mode 2 (additional[0]) must target FilteredAbility, NOT AnyEntry.
    let mode2_target = match &sublime.kind {
        ProgramKind::Spell(spell) => {
            &spell
                .modes
                .as_ref()
                .expect("Sublime Epiphany must have SpellModes")
                .additional[0]
                .target
        }
        other => panic!("expected Spell for Sublime Epiphany, got {other:?}"),
    };
    assert!(
        matches!(
            &**mode2_target,
            BodyTarget::StackEntry(StackTargetKind::FilteredAbility {
                activated_only: false,
                triggered_only: false,
                ..
            })
        ),
        "Sublime Epiphany mode 2 must target StackTargetKind::FilteredAbility, got {mode2_target:?}"
    );

    // 1. Casting mode 2 targeting a Grizzly Bears spell on the stack MUST fail.
    let mut g_spell = start_game(
        BOB,
        vec![
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sublime.clone(),
            },
            SeedCard {
                card: CardId(21),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bears,
            },
        ],
        &[(BOB, ManaType::Green, 2), (ALICE, ManaType::Blue, 6)],
    );
    let bears_hand = object_id(&g_spell, 21);
    g_spell = submit(
        &g_spell,
        BOB,
        GameCommand::CastWithResources {
            spell: bears_hand,
            target: None,
            payment: pay_casting(&[(ManaType::Green, 2)]),
        },
    );
    g_spell = pass(&g_spell); // Bob passes priority to Alice
    let bears_stack_id = g_spell.execution().window().entries()[0].id();
    let sublime_hand = object_id(&g_spell, 20);

    let payment_mode2 = CastingPayment {
        mana: Some(pay_mana_payment(&[(ManaType::Blue, 6)])),
        modes: vec![CastMode {
            mode: 1,
            target: Some(TargetRef::Stack(bears_stack_id)),
            targets: vec![],
        }],
        ..CastingPayment::default()
    };
    assert!(
        try_submit(
            &g_spell,
            ALICE,
            GameCommand::CastWithResources {
                spell: sublime_hand,
                target: None,
                payment: payment_mode2,
            },
        )
        .is_err(),
        "Sublime Epiphany mode 2 must reject targeting a spell on the stack"
    );

    // 2. Casting mode 2 targeting Bob's activated ability MUST succeed and counter it.
    let mut g_ab = start_game(
        BOB,
        vec![
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sublime,
            },
            SeedCard {
                card: CardId(22),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: archivist,
            },
            SeedCard {
                card: CardId(23),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island,
            },
        ],
        &[(ALICE, ManaType::Blue, 6)],
    );
    let archivist_id = object_id(&g_ab, 22);
    g_ab = submit(
        &g_ab,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: archivist_id,
            ability: archivist_ab,
            payment: None,
        },
    );
    g_ab = pass(&g_ab);
    let ability_stack_id = g_ab.execution().window().entries()[0].id();
    let sublime_hand = object_id(&g_ab, 20);

    let payment_mode2 = CastingPayment {
        mana: Some(pay_mana_payment(&[(ManaType::Blue, 6)])),
        modes: vec![CastMode {
            mode: 1,
            target: Some(TargetRef::Stack(ability_stack_id)),
            targets: vec![],
        }],
        ..CastingPayment::default()
    };
    g_ab = submit(
        &g_ab,
        ALICE,
        GameCommand::CastWithResources {
            spell: sublime_hand,
            target: None,
            payment: payment_mode2,
        },
    );
    g_ab = pass_until_idle(g_ab);

    assert_eq!(
        card_zone(&g_ab, 23),
        ObjectZone::Library(BOB),
        "Bob's activated ability was countered, so Bob must NOT have drawn the library card"
    );
}

#[test]
fn brokers_confluence_counter_ability_mode_rejects_spell() {
    let confluence = compile_program(
        "Brokers Confluence",
        Some("{1}{G}{W}{U}"),
        "Instant",
        "Choose three. You may choose the same mode more than once.\n• Up to one target creature gets +1/+0 and gains double strike until end of turn.\n• Target creature you control fights target creature you don't control.\n• Counter target activated or triggered ability.",
        None,
    );
    let bolt = compile_program(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );

    let mode3_target = match &confluence.kind {
        ProgramKind::Spell(spell) => {
            &spell
                .modes
                .as_ref()
                .expect("Brokers Confluence must have SpellModes")
                .additional[1]
                .target
        }
        other => panic!("expected Spell for Brokers Confluence, got {other:?}"),
    };
    assert!(
        matches!(
            &**mode3_target,
            BodyTarget::StackEntry(StackTargetKind::FilteredAbility {
                activated_only: false,
                triggered_only: false,
                ..
            })
        ),
        "Brokers Confluence mode 3 must target StackTargetKind::FilteredAbility, got {mode3_target:?}"
    );

    let mut g = start_game(
        BOB,
        vec![
            SeedCard {
                card: CardId(30),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: confluence,
            },
            SeedCard {
                card: CardId(31),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (BOB, ManaType::Red, 1),
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
        ],
    );
    let bolt_hand = object_id(&g, 31);
    g = submit(
        &g,
        BOB,
        GameCommand::CastWithResources {
            spell: bolt_hand,
            target: Some(TargetRef::Player(ALICE)),
            payment: pay_casting(&[(ManaType::Red, 1)]),
        },
    );
    g = pass(&g);
    let bolt_stack_id = g.execution().window().entries()[0].id();
    let conf_hand = object_id(&g, 30);

    let payment = CastingPayment {
        mana: Some(pay_mana_payment(&[
            (ManaType::Green, 2),
            (ManaType::White, 1),
            (ManaType::Blue, 1),
        ])),
        modes: vec![
            CastMode {
                mode: 2,
                target: Some(TargetRef::Stack(bolt_stack_id)),
                targets: vec![],
            },
            CastMode {
                mode: 2,
                target: Some(TargetRef::Stack(bolt_stack_id)),
                targets: vec![],
            },
            CastMode {
                mode: 2,
                target: Some(TargetRef::Stack(bolt_stack_id)),
                targets: vec![],
            },
        ],
        ..CastingPayment::default()
    };
    assert!(
        try_submit(
            &g,
            ALICE,
            GameCommand::CastWithResources {
                spell: conf_hand,
                target: None,
                payment,
            },
        )
        .is_err(),
        "Brokers Confluence mode 3 must reject targeting Lightning Bolt spell on the stack"
    );
}

// ---------------------------------------------------------------------------
// Tag 3: dealt_damage_trigger_subject_returns_none
// ---------------------------------------------------------------------------

#[test]
fn hungering_hydra_dealt_damage_trigger_adds_counters() {
    let hydra = compile_program(
        "Hungering Hydra",
        Some("{X}{G}"),
        "Creature — Hydra",
        "Hungering Hydra can't be blocked by more than one creature.\nHungering Hydra enters with X +1/+1 counters on it.\nWhenever Hungering Hydra is dealt damage, put that many +1/+1 counters on it.",
        Some(("0", "0")),
    );
    let shock = compile_program(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );

    let mut g = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(40),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hydra,
            },
            SeedCard {
                card: CardId(41),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Green, 4), (BOB, ManaType::Red, 1)],
    );

    // Alice casts Hungering Hydra with X = 3 ({3}{G}) -> enters as 3/3 with 3 +1/+1 counters.
    let hydra_hand = object_id(&g, 40);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: hydra_hand,
            target: None,
            payment: CastingPayment {
                mana: Some(pay_mana_payment(&[(ManaType::Green, 4)])),
                chosen_x: Some(3.into()),
                ..CastingPayment::default()
            },
        },
    );
    g = pass_until_idle(g);

    let hydra_bf = object_id(&g, 40);
    assert_eq!(card_zone(&g, 40), ObjectZone::Battlefield);
    assert_eq!(
        pt_of(&g, hydra_bf),
        (3.into(), 3.into()),
        "Hungering Hydra should start as 3/3 with 3 +1/+1 counters"
    );

    // Alice passes priority; Bob casts Shock dealing 2 damage to Hungering Hydra.
    g = pass(&g);
    let shock_hand = object_id(&g, 41);
    g = submit(
        &g,
        BOB,
        GameCommand::CastWithResources {
            spell: shock_hand,
            target: Some(TargetRef::Object(hydra_bf)),
            payment: pay_casting(&[(ManaType::Red, 1)]),
        },
    );
    g = pass_until_idle(g);

    assert_eq!(
        pt_of(&g, hydra_bf),
        (5.into(), 5.into()),
        "Hungering Hydra must become 5/5 (2 +1/+1 counters added) when dealt 2 damage"
    );
}

#[test]
fn deep_slumber_titan_dealt_damage_trigger_untaps_it() {
    let titan = compile_program(
        "Deep-Slumber Titan",
        Some("{2}{R}{R}"),
        "Creature — Giant Warrior",
        "Deep-Slumber Titan enters tapped.\nDeep-Slumber Titan doesn't untap during your untap step.\nWhenever Deep-Slumber Titan is dealt damage, untap it.",
        Some(("7", "7")),
    );
    let shock = compile_program(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );

    let mut g = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(50),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: titan,
            },
            SeedCard {
                card: CardId(51),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Red, 4), (BOB, ManaType::Red, 1)],
    );

    let titan_hand = object_id(&g, 50);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: titan_hand,
            target: None,
            payment: pay_casting(&[(ManaType::Red, 4)]),
        },
    );
    g = pass_until_idle(g);

    let titan_bf = object_id(&g, 50);
    assert_eq!(card_zone(&g, 50), ObjectZone::Battlefield);
    assert!(
        is_tapped(&g, titan_bf),
        "Deep-Slumber Titan must enter tapped"
    );

    // Alice passes priority; Bob casts Shock dealing 2 damage to Deep-Slumber Titan.
    g = pass(&g);
    let shock_hand = object_id(&g, 51);
    g = submit(
        &g,
        BOB,
        GameCommand::CastWithResources {
            spell: shock_hand,
            target: Some(TargetRef::Object(titan_bf)),
            payment: pay_casting(&[(ManaType::Red, 1)]),
        },
    );
    g = pass_until_idle(g);

    assert!(
        !is_tapped(&g, titan_bf),
        "Deep-Slumber Titan must untap when dealt damage"
    );
}
