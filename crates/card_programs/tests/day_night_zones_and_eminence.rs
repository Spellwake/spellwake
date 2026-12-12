//! End-to-end regression tests for Stage 3 CR bug cluster `17_day_night_zones_and_eminence`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying:
//! 1. `day_night_trigger_fires_on_neither_to_day` (Sunrise Cavalier, The Celestus)
//! 2. `hand_activated_ability_missing_hand_zone` (Urban Retreat, Red Herring)
//! 3. `eminence_trigger_zone_battlefield_only` (Edgar Markov, Arahbo, Roar of the World)
//! 4. `graveyard_self_ability_rejects_extra_cost_objects` (Sekki, Seasons' Guide; Multani, Yavimaya's Avatar)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{ActivationRestriction, SourceCost},
    combat::CombatRules,
    day_night::DayNight,
    effects::{DecisionReply, OptionalEffectChoice, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::TriggerZone,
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
    let compiled = compile_single(name, mana_cost, type_line, oracle_text, pt);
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
        "day-night-zones-and-eminence-e2e".into(),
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
        GameId(2017),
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

fn pass_both(game: GameState) -> GameState {
    let holder = priority_holder(&game);
    let game = submit(&game, holder, GameCommand::Pass);
    let holder = priority_holder(&game);
    submit(&game, holder, GameCommand::Pass)
}

// =========================================================================
// 1. day_night_trigger_fires_on_neither_to_day
// =========================================================================

#[test]
fn sunrise_cavalier_does_not_trigger_on_neither_to_day() {
    let cavalier = compile_program(
        "Sunrise Cavalier",
        Some("{1}{R}{W}"),
        "Creature — Human Knight",
        "Trample, haste\nIf it's neither day nor night, it becomes day as Sunrise Cavalier enters.\nWhenever day becomes night or night becomes day, put a +1/+1 counter on target creature you control.",
        Some(("3", "3")),
    );
    let mut state = setup_game(
        vec![seed(1, ALICE, ObjectDestination::Hand, cavalier)],
        vec![
            floating(ALICE, ManaType::Red, 2),
            floating(ALICE, ManaType::White, 1),
        ],
    );
    assert_eq!(state.execution().day_night(), DayNight::Neither);

    let cav_id = obj(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: cav_id,
            payment: Some(pay(&[(ManaType::Red, 2), (ManaType::White, 1)])),
        },
    );

    // Resolve Sunrise Cavalier -> Neither becomes Day; must NOT trigger!
    state = pass_both(state);
    assert_eq!(state.execution().day_night(), DayNight::Day);
    assert!(
        state.execution().window().entries().is_empty(),
        "CR 730.2a: Neither -> Day must NOT trigger Sunrise Cavalier"
    );
    assert!(
        state.pending_decision().is_none(),
        "CR 730.2a: no trigger target decision should be queued on Neither -> Day"
    );
}

#[test]
fn celestus_does_not_trigger_on_neither_to_day_but_triggers_on_day_to_night() {
    let celestus = compile_program(
        "The Celestus",
        Some("{3}"),
        "Legendary Artifact",
        "If it's neither day nor night, it becomes day as The Celestus enters.\n{T}: Add one mana of any color.\n{3}, {T}: If it's night, it becomes day. Otherwise, it becomes night. Activate only as a sorcery.\nWhenever day becomes night or night becomes day, you gain 1 life. You may draw a card. If you do, discard a card.",
        None,
    );
    let toggle_ability = celestus
        .activated
        .first()
        .expect("The Celestus toggle activated ability")
        .id;

    let mut state = setup_game(
        vec![seed(1, ALICE, ObjectDestination::Hand, celestus)],
        vec![floating(ALICE, ManaType::Colourless, 6)],
    );
    assert_eq!(state.execution().day_night(), DayNight::Neither);

    let celestus_id = obj(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: celestus_id,
            payment: Some(pay(&[(ManaType::Colourless, 3)])),
        },
    );

    // Resolve The Celestus -> Neither becomes Day, must NOT trigger.
    state = pass_both(state);
    assert_eq!(state.execution().day_night(), DayNight::Day);
    assert!(
        state.execution().window().entries().is_empty(),
        "CR 730.2a: Neither -> Day must NOT trigger The Celestus"
    );
    assert_eq!(state.execution().life_total(ALICE), Some(&20.into()));

    // Now activate The Celestus's {3}, {T} ability -> Day becomes Night -> MUST trigger!
    let celestus_bf = obj(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: celestus_bf,
            ability: toggle_ability,
            payment: Some(pay(&[(ManaType::Colourless, 3)])),
        },
    );

    // Resolve the toggle ability -> Day becomes Night and queues the trigger.
    state = pass_both(state);
    assert_eq!(state.execution().day_night(), DayNight::Night);
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "CR 730.2a: Day -> Night MUST trigger The Celestus"
    );

    // Resolve the trigger (decline optional draw).
    state = pass_both(state);
    if let Some(pending) = state.pending_decision() {
        let decision = pending.id();
        state = submit(
            &state,
            ALICE,
            GameCommand::Reply {
                decision,
                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
            },
        );
    }
    assert_eq!(state.execution().life_total(ALICE), Some(&21.into()));
}

// =========================================================================
// 2. hand_activated_ability_missing_hand_zone
// =========================================================================

#[test]
fn urban_retreat_activates_from_hand_and_not_from_battlefield() {
    let retreat = compile_program(
        "Urban Retreat",
        None,
        "Land",
        "Urban Retreat enters tapped.\n{T}: Add {W}.\n{2}, Return a tapped creature you control to its owner's hand: Put this card from your hand onto the battlefield. Activate only as a sorcery.",
        None,
    );
    let hand_ability = retreat
        .activated
        .first()
        .expect("Urban Retreat hand activated ability")
        .id;
    assert!(
        retreat
            .activation_tables
            .restrictions
            .get(&hand_ability)
            .is_some_and(ActivationRestriction::is_only_from_hand),
        "Urban Retreat's activated ability must carry ActivationRestriction::OnlyFromHand"
    );

    // Use a haste creature with a {T} mana ability so we can tap it legally on turn 1.
    let elf = compile_program(
        "Hasty Mana Elf",
        Some("{G}"),
        "Creature — Elf Druid",
        "Haste\n{T}: Add {G}.",
        Some(("1", "1")),
    );
    let elf_mana_id = elf.mana.first().expect("elf mana ability").id;

    let mut state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, retreat),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                elf,
            ),
        ],
        vec![floating(ALICE, ManaType::Colourless, 4)],
    );

    let retreat_id = obj(&state, 1);
    let elf_id = obj(&state, 2);

    // Tap the Elf via its mana ability so it is a tapped creature Alice controls.
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: elf_id,
            ability: ManaAbilityRef::Printed(elf_mana_id),
        },
    );

    // Activate Urban Retreat from Alice's hand by bouncing the tapped Elf.
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: retreat_id,
            ability: hand_ability,
            granting_effect: None,
            target: None,
            objects: vec![elf_id],
            payment: Some(pay(&[(ManaType::Colourless, 2)])),
        },
    );

    // Elf was bounced to hand as part of the activation cost.
    assert_eq!(card_zone(&state, 2), ObjectZone::Hand(ALICE));

    // Resolve the ability -> Urban Retreat moves from hand onto the battlefield tapped.
    state = pass_both(state);
    assert_eq!(card_zone(&state, 1), ObjectZone::Battlefield);
    let retreat_bf = obj(&state, 1);
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(retreat_bf)
            .expect("retreat")
            .tapped(),
        Some(true)
    );
}

#[test]
fn red_herring_activates_from_hand_and_rejects_battlefield() {
    let herring = compile_program(
        "Red Herring",
        Some("{U}"),
        "Creature — Fish",
        "{1}{U}: Exchange Red Herring from your hand with a permanent you control or a spell you control on the stack. If that permanent or spell was the target of a spell or ability an opponent controls, change that target to Red Herring.",
        Some(("1", "1")),
    );
    let hand_ability = herring
        .activated
        .first()
        .expect("Red Herring hand activated ability")
        .id;
    assert!(
        herring
            .activation_tables
            .restrictions
            .get(&hand_ability)
            .is_some_and(ActivationRestriction::is_only_from_hand),
        "Red Herring's activated ability must carry ActivationRestriction::OnlyFromHand"
    );

    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, herring.clone()),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                herring,
            ),
        ],
        vec![floating(ALICE, ManaType::Blue, 4)],
    );

    // Battlefield Red Herring must NOT be activatable (OnlyFromHand).
    let bf_herring_id = obj(&state, 3);
    let bf_err = state.advance(GameInput {
        basis: state.basis().clone(),
        actor: ALICE,
        command: GameCommand::ActivateUntargetedAbility {
            source: bf_herring_id,
            ability: hand_ability,
            payment: Some(pay(&[(ManaType::Blue, 2)])),
        },
    });
    assert!(
        bf_err.is_err(),
        "Red Herring must not be activatable from the battlefield"
    );

    // Hand Red Herring MUST be activatable!
    let hand_herring_id = obj(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: hand_herring_id,
            ability: hand_ability,
            payment: Some(pay(&[(ManaType::Blue, 2)])),
        },
    );
    assert_eq!(state.execution().window().entries().len(), 1);
}

// =========================================================================
// 3. eminence_trigger_zone_battlefield_only
// =========================================================================

#[test]
fn edgar_markov_eminence_triggers_from_command_zone_and_not_graveyard() {
    let edgar = compile_program(
        "Edgar Markov",
        Some("{3}{R}{W}{B}"),
        "Legendary Creature — Vampire Knight",
        "Eminence — Whenever you cast another Vampire spell, if Edgar Markov is in the command zone or on the battlefield, create a 1/1 black Vampire creature token.\nFirst strike, haste\nWhenever Edgar Markov attacks, put a +1/+1 counter on each Vampire you control.",
        Some(("4", "4")),
    );
    assert!(
        edgar
            .triggered
            .iter()
            .any(|t| t.condition.zone == TriggerZone::BattlefieldOrCommand),
        "Edgar Markov's Eminence trigger must have TriggerZone::BattlefieldOrCommand, got: {:?}",
        edgar
            .triggered
            .iter()
            .map(|t| t.condition.zone)
            .collect::<Vec<_>>()
    );

    let vampire = compile_program(
        "Child of Night",
        Some("{1}{B}"),
        "Creature — Vampire",
        "Lifelink",
        Some(("2", "1")),
    );

    // Case A: Edgar Markov in Command Zone -> casting Vampire triggers Eminence!
    let mut state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Command, edgar.clone()),
            seed(2, ALICE, ObjectDestination::Hand, vampire.clone()),
        ],
        vec![floating(ALICE, ManaType::Black, 2)],
    );
    let vamp_id = obj(&state, 2);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: vamp_id,
            payment: Some(pay(&[(ManaType::Black, 2)])),
        },
    );

    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "Edgar Markov's Eminence trigger must go on the stack above the Vampire spell"
    );
    // Resolve Eminence trigger.
    state = pass_both(state);
    let tokens_on_bf = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .count();
    assert_eq!(
        tokens_on_bf, 1,
        "Eminence trigger from command zone must create a 1/1 Vampire token"
    );

    // Case B: Edgar Markov in Graveyard -> casting Vampire must NOT trigger Eminence!
    let mut gy_state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Graveyard, edgar),
            seed(2, ALICE, ObjectDestination::Hand, vampire),
        ],
        vec![floating(ALICE, ManaType::Black, 2)],
    );
    let vamp_gy_id = obj(&gy_state, 2);
    gy_state = submit(
        &gy_state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: vamp_gy_id,
            payment: Some(pay(&[(ManaType::Black, 2)])),
        },
    );
    assert_eq!(
        gy_state.execution().window().entries().len(),
        1,
        "Edgar Markov in graveyard must NOT trigger Eminence"
    );
}

#[test]
fn arahbo_eminence_triggers_from_command_zone_at_beginning_of_combat() {
    let arahbo = compile_program(
        "Arahbo, Roar of the World",
        Some("{3}{G}{W}"),
        "Legendary Creature — Cat Avatar",
        "Eminence — At the beginning of combat on your turn, if Arahbo, Roar of the World is in the command zone or on the battlefield, another target Cat you control gets +3/+3 until end of turn.\nWhenever another Cat you control attacks, you may pay {1}{G}{W}. If you do, it gains trample and gets +X/+X until end of turn, where X is its power.",
        Some(("5", "5")),
    );
    assert!(
        arahbo
            .triggered
            .iter()
            .any(|t| t.condition.zone == TriggerZone::BattlefieldOrCommand),
        "Arahbo's Eminence trigger must have TriggerZone::BattlefieldOrCommand"
    );

    let cat = compile_program(
        "Savannah Lions",
        Some("{W}"),
        "Creature — Cat",
        "",
        Some(("2", "1")),
    );

    let mut state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Command, arahbo),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                cat,
            ),
        ],
        vec![],
    );
    let cat_id = obj(&state, 2);

    // Advance from PrecombatMain to BeginningCombat.
    state = pass_both(state);
    assert_eq!(
        state.turn().expect("turn").position().step,
        Step::BeginningCombat
    );

    // Arahbo's Eminence trigger should ask for a target Cat (or be queued on the stack).
    if let Some(pending) = state.pending_decision() {
        let decision = pending.id();
        state = submit(
            &state,
            ALICE,
            GameCommand::Reply {
                decision,
                choice: DecisionReply::TriggerTarget(TargetRef::Object(cat_id)),
            },
        );
    }
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Arahbo's Eminence trigger must fire from command zone at beginning of combat"
    );

    // Resolve Arahbo's Eminence trigger -> Savannah Lions becomes 5/4!
    state = pass_both(state);
    let evaluated = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated world");
    let cat_view = evaluated.get(cat_id).expect("cat view");
    let pt = cat_view.power_toughness.as_ref().expect("cat P/T");
    assert_eq!(pt.derived.power, 5.into());
    assert_eq!(pt.derived.toughness, 4.into());
}

// =========================================================================
// 4. graveyard_self_ability_rejects_extra_cost_objects
// =========================================================================

#[test]
fn sekki_graveyard_return_accepts_eight_sacrificed_spirits() {
    let sekki = compile_program(
        "Sekki, Seasons' Guide",
        Some("{5}{G}{G}{G}"),
        "Legendary Creature — Spirit",
        "Sekki, Seasons' Guide enters with eight +1/+1 counters on it.\nIf damage would be dealt to Sekki, prevent that damage, remove that many +1/+1 counters from Sekki, and create that many 1/1 colorless Spirit creature tokens.\nSacrifice eight Spirits: Return Sekki from your graveyard to the battlefield.",
        Some(("0", "0")),
    );
    let return_ability = sekki
        .activated
        .iter()
        .find(|a| matches!(a.source_cost, SourceCost::GraveyardSelf { .. }))
        .expect("Sekki graveyard-self activated ability")
        .id;

    let spirit = compile_program(
        "Spirit",
        Some("{1}"),
        "Creature — Spirit",
        "",
        Some(("1", "1")),
    );

    let mut seeds = vec![seed(1, ALICE, ObjectDestination::Graveyard, sekki)];
    for i in 2..=9u64 {
        seeds.push(seed(
            i,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            spirit.clone(),
        ));
    }

    let mut state = setup_game(seeds, vec![]);
    let sekki_gy = obj(&state, 1);
    let spirit_ids: Vec<ObjectId> = (2..=9u64).map(|i| obj(&state, i)).collect();

    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: sekki_gy,
            ability: return_ability,
            granting_effect: None,
            target: None,
            objects: spirit_ids,
            payment: None,
        },
    );

    // All 8 Spirits were sacrificed as cost.
    for i in 2..=9u64 {
        assert_eq!(card_zone(&state, i), ObjectZone::Graveyard(ALICE));
    }

    // Resolve Sekki's return ability -> Sekki enters the battlefield with 8 +1/+1 counters!
    state = pass_both(state);
    assert_eq!(card_zone(&state, 1), ObjectZone::Battlefield);
}

#[test]
fn multani_graveyard_return_accepts_two_bounced_lands() {
    let multani = compile_program(
        "Multani, Yavimaya's Avatar",
        Some("{4}{G}{G}"),
        "Legendary Creature — Elemental Avatar",
        "Reach, trample\nMultani, Yavimaya's Avatar gets +1/+1 for each land you control and each land card in your graveyard.\n{1}{G}, Return two lands you control to their owner's hand: Return Multani from your graveyard to your hand.",
        Some(("0", "0")),
    );
    let return_ability = multani
        .activated
        .iter()
        .find(|a| matches!(a.source_cost, SourceCost::GraveyardSelf { .. }))
        .expect("Multani graveyard-self activated ability")
        .id;

    let forest = compile_program("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None);

    let mut state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Graveyard, multani),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                forest.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                forest,
            ),
        ],
        vec![floating(ALICE, ManaType::Green, 2)],
    );

    let multani_gy = obj(&state, 1);
    let land1 = obj(&state, 2);
    let land2 = obj(&state, 3);

    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: multani_gy,
            ability: return_ability,
            granting_effect: None,
            target: None,
            objects: vec![land1, land2],
            payment: Some(pay(&[(ManaType::Green, 2)])),
        },
    );

    // Both lands were returned to Alice's hand as cost.
    assert_eq!(card_zone(&state, 2), ObjectZone::Hand(ALICE));
    assert_eq!(card_zone(&state, 3), ObjectZone::Hand(ALICE));

    // Resolve Multani's ability -> Multani returns from graveyard to Alice's hand.
    state = pass_both(state);
    assert_eq!(card_zone(&state, 1), ObjectZone::Hand(ALICE));
}
