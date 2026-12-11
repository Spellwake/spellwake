//! End-to-end regression tests for Wave 4 batch `37_wave4_batch_03`:
//! 1. `and_or_dual_type_selection_capped_at_one`:
//!    - Benefaction of Rhonas ("a creature card and/or an enchantment card from among them")
//!    - Ojer Kaslem, Deepest Growth ("a creature card and/or a land card from among them")
//! 2. `augment_runtime_unimplemented`:
//!    - Humming- + Dirty Rat (trigger header splice, P/T delta, Flying, Bird Rat, sorcery timing, single-augment cap)
//!    - Bat- + Dirty Rat (death-trigger header splice)
//!    - Steam-Powered + Dirty Rat (activated header splice `{5}:`)
//! 3. `blood_token_activation_inconsistent_program`:
//!    - Ivora, Insatiable Heir (ETB Blood token activation with `{1}, {T}, Discard a card, Sacrifice: Draw a card`)
//!    - Voldaren Estate (Blood token activation + `{T}, Pay 1 life: Add one mana of any color. Spend this mana only to cast a Vampire spell.` allowing Kindred Instant — Vampire per CR 205.3m/308.2)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::{
    custom_card::{CustomCardCompileInput, CustomCardFaceRules, compile_custom_card},
    v2_lowering::compile_v2_with_reason,
};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{
        CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType,
        RestrictedManaSpend,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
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
) -> Program {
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
    let compiled = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread");
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn compile_with_layout(
    layout: &str,
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    let card = InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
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
        legalities: Default::default(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test",
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_v2_with_reason(&card, &vocab))
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread")
        .unwrap_or_else(|e| panic!("{name} ({layout}) must compile: {e:?}"))
}

fn forest_program() -> Program {
    compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn start_game(mut cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let filler = forest_program();
    let mut next_id = 1000u64;
    for owner in [ALICE, BOB] {
        for _ in 0..10 {
            cards.push(SeedCard {
                card: CardId(next_id),
                owner,
                destination: ObjectDestination::LibraryBottom,
                program: filler.clone(),
            });
            next_id += 1;
        }
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave4-batch-03-e2e".into(),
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
        ALICE,
        cards,
        battlefield_order,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(4003),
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

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|e| panic!("command {command:?} failed for {actor:?}: {e:?}"))
        .into_state()
}

fn try_submit(
    state: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        })
        .map(|t| t.into_state())
}

fn priority_holder(state: &GameState) -> SeatId {
    match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority ready, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    }
}

fn pass(state: &GameState) -> GameState {
    let holder = priority_holder(state);
    submit(state, holder, GameCommand::Pass)
}

fn reply(state: &GameState, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("pending decision");
    submit(
        state,
        decision.chooser(),
        GameCommand::Reply {
            decision: decision.id(),
            choice,
        },
    )
}

fn pay_mana(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: std::collections::BTreeMap::new(),
    })
}

fn object_of_card(state: &GameState, card: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
        .clone()
}

fn pass_until_prompt_or_empty_stack(mut state: GameState) -> GameState {
    for _ in 0..40 {
        if let Some(decision) = state.pending_decision() {
            if let RuleFrame::TimestampOrder(order) = decision.frame() {
                let choice = DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                );
                state = reply(&state, choice);
                continue;
            }
            return state;
        }
        if state.execution().window().entries().is_empty() {
            return state;
        }
        state = pass(&state);
    }
    state
}

fn advance_to_attackers_prompt(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
        ) {
            return state;
        }
        assert!(
            state.pending_decision().is_none(),
            "unexpected prompt while advancing to attackers: {:?}",
            state.pending_decision()
        );
        state = pass(&state);
    }
    panic!(
        "failed to reach DeclareAttackers prompt; currently at {:?}",
        state.turn().map(|t| t.position())
    );
}

fn seed_card(id: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination,
        program,
    }
}

// =============================================================================
// 1. and_or_dual_type_selection_capped_at_one
// =============================================================================

#[test]
fn benefaction_of_rhonas_selects_both_creature_and_enchantment() {
    let benefaction = compile_single(
        "Benefaction of Rhonas",
        Some("{2}{G}"),
        "Sorcery",
        "Reveal the top five cards of your library. You may put a creature card and/or an enchantment card from among them into your hand. Put the rest into your graveyard.",
        None,
    );
    let bear = compile_single(
        "Runeclaw Bear",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let ench = compile_single(
        "Glorious Anthem",
        Some("{1}{W}{W}"),
        "Enchantment",
        "",
        None,
    );
    let forest = forest_program();

    // LibraryTop pushes onto the top in order, so seed bottom-to-top for the top 5 cards:
    // Forests (4, 5, 6), Glorious Anthem (3), Bear (2).
    let state = start_game(
        vec![
            seed_card(1, ALICE, ObjectDestination::Hand, benefaction),
            seed_card(4, ALICE, ObjectDestination::LibraryTop, forest.clone()),
            seed_card(5, ALICE, ObjectDestination::LibraryTop, forest.clone()),
            seed_card(6, ALICE, ObjectDestination::LibraryTop, forest),
            seed_card(3, ALICE, ObjectDestination::LibraryTop, ench),
            seed_card(2, ALICE, ObjectDestination::LibraryTop, bear),
        ],
        &[(ALICE, ManaType::Green, 3)],
    );

    let benefaction_id = object_of_card(&state, 1).id();
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: benefaction_id,
            payment: pay_mana(&[(ManaType::Green, 3)]),
        },
    );
    let mut state = pass_until_prompt_or_empty_stack(state);

    // If wrapped in an OptionalEffect yes/no prompt, accept it.
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        state = reply(
            &state,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }

    // Prompt 1: pick a creature card (0..=1) from the revealed top 5 -> pick Bear (CardId 2).
    assert!(
        matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::PromptChoice(_))
        ),
        "expected PromptChoice for creature card, got {:?}",
        state.pending_decision()
    );
    let bear_id = object_of_card(&state, 2).id();
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_id])),
    );

    // Prompt 2: pick an enchantment card (0..=1) from the remaining revealed cards -> pick Glorious Anthem (CardId 3).
    assert!(
        matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::PromptChoice(_))
        ),
        "expected PromptChoice for enchantment card, got {:?}",
        state.pending_decision()
    );
    let ench_id = object_of_card(&state, 3).id();
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![ench_id])),
    );

    let state = pass_until_prompt_or_empty_stack(state);
    assert!(
        state.pending_decision().is_none(),
        "unexpected trailing prompt: {:?}",
        state.pending_decision()
    );

    // Both Bear and Glorious Anthem must be in Alice's hand!
    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Hand(ALICE),
        "creature card must be put into hand"
    );
    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Hand(ALICE),
        "enchantment card must also be put into hand"
    );

    // The remaining 3 Forests must be in Alice's graveyard.
    for cid in [4, 5, 6] {
        assert_eq!(
            object_of_card(&state, cid).zone(),
            ObjectZone::Graveyard(ALICE),
            "unchosen revealed card CardId({cid}) must be put into graveyard"
        );
    }
}

#[test]
fn ojer_kaslem_combat_damage_puts_both_creature_and_land_onto_battlefield() {
    let ojer = compile_single(
        "Ojer Kaslem, Deepest Growth",
        Some("{3}{G}{G}"),
        "Legendary Creature — God",
        "Trample\nWhenever Ojer Kaslem deals combat damage to a player, reveal that many cards from the top of your library. You may put a creature card and/or a land card from among them onto the battlefield. Put the rest on the bottom of your library in a random order.",
        Some(("6", "5")),
    );
    let bear = compile_single(
        "Runeclaw Bear",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let forest = forest_program();
    let filler = compile_single(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );

    // Top 6 cards of Alice's library: Bear (2), Forest (3), 4 Shocks (4, 5, 6, 7).
    let state = start_game(
        vec![
            seed_card(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                ojer,
            ),
            seed_card(4, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed_card(5, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed_card(6, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed_card(7, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed_card(3, ALICE, ObjectDestination::LibraryTop, forest),
            seed_card(2, ALICE, ObjectDestination::LibraryTop, bear),
            // Card drawn on Turn 3 draw step before Ojer Kaslem can attack without summoning sickness:
            seed_card(8, ALICE, ObjectDestination::LibraryTop, filler),
        ],
        &[],
    );

    let ojer_id = object_of_card(&state, 1).id();

    let mut state = advance_to_attackers_prompt(state);
    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: ojer_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );

    for _ in 0..40 {
        match state.pending_decision().map(|d| d.frame()) {
            Some(RuleFrame::Combat(CombatDecision::Blockers(_))) => {
                state = reply(&state, DecisionReply::DeclareBlockers(vec![]));
            }
            Some(RuleFrame::OptionalEffect(_)) => {
                state = reply(
                    &state,
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                );
            }
            Some(RuleFrame::PromptChoice(_)) => break,
            Some(RuleFrame::TimestampOrder(order)) => {
                let choice = DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                );
                state = reply(&state, choice);
            }
            Some(other) => panic!("unexpected prompt during combat: {other:?}"),
            None => {
                state = pass(&state);
            }
        }
    }

    assert_eq!(
        state.execution().life_total(BOB),
        Some(&14.into()),
        "Bob took 6 combat damage"
    );

    // Prompt 1: pick creature card -> Bear (CardId 2)
    let bear_id = object_of_card(&state, 2).id();
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_id])),
    );

    // Prompt 2: pick land card -> Forest (CardId 3)
    assert!(
        matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::PromptChoice(_))
        ),
        "expected second PromptChoice for land card, got {:?}",
        state.pending_decision()
    );
    let forest_id = object_of_card(&state, 3).id();
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![forest_id])),
    );

    let state = pass_until_prompt_or_empty_stack(state);
    assert!(
        state.pending_decision().is_none(),
        "unexpected trailing prompt: {:?}",
        state.pending_decision()
    );

    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Battlefield,
        "creature card must enter the battlefield"
    );
    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Battlefield,
        "land card must also enter the battlefield"
    );
}

// =============================================================================
// 2. augment_runtime_unimplemented
// =============================================================================

#[test]
fn augment_humming_combines_with_host_and_triggers_on_attack() {
    let host = compile_with_layout(
        "host",
        "Dirty Rat",
        Some("{1}{B}"),
        "Host Creature — Rat",
        "When this creature enters, target opponent discards a card.",
        Some(("1", "1")),
    );
    let humming = compile_with_layout(
        "augment",
        "Humming-",
        Some(""),
        "Creature — Bird",
        "Flying\nWhenever you attack with two or more creatures,\nAugment {3}{W}",
        Some(("+2", "+3")),
    );
    let bear = compile_single(
        "Runeclaw Bear",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bob_hand_card = forest_program();

    let state = start_game(
        vec![
            seed_card(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                host,
            ),
            seed_card(2, ALICE, ObjectDestination::Hand, humming.clone()),
            seed_card(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed_card(4, BOB, ObjectDestination::Hand, bob_hand_card),
            seed_card(5, ALICE, ObjectDestination::Hand, humming),
        ],
        &[(ALICE, ManaType::White, 8)],
    );

    let host_id = object_of_card(&state, 1).id();
    let humming_id = object_of_card(&state, 2).id();
    let bear_id = object_of_card(&state, 3).id();
    let second_humming_id = object_of_card(&state, 5).id();

    // Non-host creature cannot be augmented.
    assert!(
        try_submit(
            &state,
            ALICE,
            GameCommand::Augment {
                source: humming_id,
                host: bear_id,
                payment: pay_mana(&[(ManaType::White, 4)]),
            },
        )
        .is_err(),
        "augmenting a non-Host creature must fail"
    );

    // Augment Humming- onto Dirty Rat during Alice's main phase.
    let state = submit(
        &state,
        ALICE,
        GameCommand::Augment {
            source: humming_id,
            host: host_id,
            payment: pay_mana(&[(ManaType::White, 4)]),
        },
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Augment activated ability must go on the stack"
    );

    // Resolve Augment.
    let state = pass_until_prompt_or_empty_stack(state);

    // Humming- is now combined onto Dirty Rat (same ObjectId, is_augmented == true).
    let host_obj = state.execution().window().cards().get(host_id).unwrap();
    assert!(host_obj.is_augmented(), "host must be marked augmented");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .current_identity(CardId(2)),
        Some(host_id),
        "augment card identity must map to combined host permanent"
    );

    // Evaluated characteristics: 3/4 (1/1 + 2/3), Flying, Bird + Rat.
    let eval = state.execution().evaluated_characteristics().unwrap();
    let host_view = eval.get(host_id).unwrap();
    let host_pt = host_view.power_toughness.as_ref().expect("combined P/T");
    assert_eq!(host_pt.derived.power, 3.into());
    assert_eq!(host_pt.derived.toughness, 4.into());
    assert!(host_view.has_keyword(KeywordAbility::Flying));
    let vocab = load_vocab();
    let bird = vocab.resolve_label("Bird").unwrap();
    let rat = vocab.resolve_label("Rat").unwrap();
    assert!(host_view.current_creature_subtypes.contains(&bird));
    assert!(host_view.current_creature_subtypes.contains(&rat));

    // Cannot augment an already-augmented host a second time.
    assert!(
        try_submit(
            &state,
            ALICE,
            GameCommand::Augment {
                source: second_humming_id,
                host: host_id,
                payment: pay_mana(&[(ManaType::White, 4)]),
            },
        )
        .is_err(),
        "augmenting an already-augmented host must fail"
    );

    // Attack with both Dirty Rat (combined) and Runeclaw Bear -> spliced trigger
    // "Whenever you attack with two or more creatures, target opponent discards a card." fires!
    let mut state = advance_to_attackers_prompt(state);
    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![
            AttackDeclaration {
                attacker: host_id,
                defender: BOB,
                defending_planeswalker: None,
            },
            AttackDeclaration {
                attacker: bear_id,
                defender: BOB,
                defending_planeswalker: None,
            },
        ]),
    );

    // Resolve the attack trigger (targeting Bob if prompted, then Bob discards CardId 4).
    for _ in 0..20 {
        match state.pending_decision().map(|d| d.frame()) {
            Some(RuleFrame::TriggerTarget(_)) => {
                state = reply(&state, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
            }
            Some(RuleFrame::PromptChoice(_)) => {
                let bob_card = object_of_card(&state, 4).id();
                state = reply(
                    &state,
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_card])),
                );
            }
            Some(RuleFrame::Combat(CombatDecision::Blockers(_))) => break,
            None if state.execution().window().entries().is_empty() => break,
            None => {
                state = pass(&state);
            }
            Some(other) => panic!("unexpected prompt during attack trigger: {other:?}"),
        }
    }

    assert_eq!(
        object_of_card(&state, 4).zone(),
        ObjectZone::Graveyard(BOB),
        "combined Humming-Dirty Rat attack trigger must force Bob to discard"
    );
}

#[test]
fn augment_steam_powered_activated_header_and_bat_trigger_header() {
    let host = compile_with_layout(
        "host",
        "Dirty Rat",
        Some("{1}{B}"),
        "Host Creature — Rat",
        "When this creature enters, target opponent discards a card.",
        Some(("1", "1")),
    );
    let steam = compile_with_layout(
        "augment",
        "Steam-Powered",
        Some(""),
        "Artifact Creature — Construct",
        "{5}:\nAugment {4}",
        Some(("+0", "+4")),
    );
    let bat = compile_with_layout(
        "augment",
        "Bat-",
        Some(""),
        "Creature — Bat",
        "Flying\nWhenever a creature dies,\nAugment {1}{B}",
        Some(("+1", "+1")),
    );
    let bob_card = forest_program();

    let state = start_game(
        vec![
            seed_card(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                host.clone(),
            ),
            seed_card(2, ALICE, ObjectDestination::Hand, steam),
            seed_card(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                host,
            ),
            seed_card(4, ALICE, ObjectDestination::Hand, bat),
            seed_card(5, BOB, ObjectDestination::Hand, bob_card),
        ],
        &[
            (ALICE, ManaType::Colourless, 10),
            (ALICE, ManaType::Black, 2),
        ],
    );

    let host1 = object_of_card(&state, 1).id();
    let steam_id = object_of_card(&state, 2).id();
    let host2 = object_of_card(&state, 3).id();
    let bat_id = object_of_card(&state, 4).id();

    // 1. Augment Steam-Powered onto host1 -> becomes Artifact Creature — Construct Rat 1/5 with "{5}: Target opponent discards a card."
    let state = submit(
        &state,
        ALICE,
        GameCommand::Augment {
            source: steam_id,
            host: host1,
            payment: pay_mana(&[(ManaType::Colourless, 4)]),
        },
    );
    let state = pass_until_prompt_or_empty_stack(state);

    let eval = state.execution().evaluated_characteristics().unwrap();
    let h1_view = eval.get(host1).unwrap();
    assert!(h1_view.has_type(CardType::Artifact));
    assert!(h1_view.has_type(CardType::Creature));
    let h1_pt = h1_view.power_toughness.as_ref().expect("Steam-Powered P/T");
    assert_eq!(h1_pt.derived.power, 1.into());
    assert_eq!(h1_pt.derived.toughness, 5.into());
    let spliced_ability_id = state
        .execution()
        .copiable_program(host1)
        .unwrap()
        .activated
        .first()
        .expect("Steam-Powered must splice an activated ability onto Dirty Rat")
        .id;

    // Activate the spliced `{5}: Target opponent discards a card.` ability!
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: host1,
            ability: spliced_ability_id,
            target: TargetRef::Player(BOB),
            payment: pay_mana(&[(ManaType::Colourless, 5)]),
        },
    );
    let mut state = pass_until_prompt_or_empty_stack(state);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::PromptChoice(_))
    ) {
        let bob_card_id = object_of_card(&state, 5).id();
        state = reply(
            &state,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_card_id])),
        );
    }
    let state = pass_until_prompt_or_empty_stack(state);
    assert_eq!(
        object_of_card(&state, 5).zone(),
        ObjectZone::Graveyard(BOB),
        "Steam-Powered spliced activated ability must make Bob discard"
    );

    // 2. Augment Bat- onto host2 -> becomes 2/2 Flying Bat Rat.
    let state = submit(
        &state,
        ALICE,
        GameCommand::Augment {
            source: bat_id,
            host: host2,
            payment: pay_mana(&[(ManaType::Black, 2)]),
        },
    );
    let state = pass_until_prompt_or_empty_stack(state);
    let eval2 = state.execution().evaluated_characteristics().unwrap();
    let h2_view = eval2.get(host2).unwrap();
    let h2_pt = h2_view.power_toughness.as_ref().expect("Bat- P/T");
    assert_eq!(h2_pt.derived.power, 2.into());
    assert_eq!(h2_pt.derived.toughness, 2.into());
    assert!(h2_view.has_keyword(KeywordAbility::Flying));
}

// =============================================================================
// 3. blood_token_activation_inconsistent_program
// =============================================================================

fn find_blood_token(state: &GameState, controller: SeatId) -> ObjectId {
    let eval = state.execution().evaluated_characteristics().unwrap();
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|obj| {
            obj.zone() == ObjectZone::Battlefield
                && obj.controller() == Some(controller)
                && eval.get(obj.id()).is_some_and(|v| {
                    v.has_type(CardType::Artifact)
                        && v.current_artifact_subtypes
                            .contains(&spellwake_engine::program::ArtifactSubtype::Blood)
                })
        })
        .expect("Blood token must exist on battlefield")
        .id()
}

#[test]
fn ivora_blood_token_activation_succeeds_and_draws_card() {
    let ivora = compile_single(
        "Ivora, Insatiable Heir",
        Some("{1}{R}"),
        "Legendary Creature — Vampire Noble",
        "Trample\nWhen Ivora enters, create a Blood token.\nWhenever Ivora deals combat damage to a player, create a Blood token.",
        Some(("2", "2")),
    );
    let discard_fodder = compile_single(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    );
    let draw_card = forest_program();

    let state = start_game(
        vec![
            seed_card(1, ALICE, ObjectDestination::Hand, ivora),
            seed_card(2, ALICE, ObjectDestination::Hand, discard_fodder),
            seed_card(3, ALICE, ObjectDestination::LibraryTop, draw_card),
        ],
        &[(ALICE, ManaType::Red, 3)],
    );

    let ivora_id = object_of_card(&state, 1).id();
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: ivora_id,
            payment: pay_mana(&[(ManaType::Red, 2)]),
        },
    );
    // Resolve Ivora and its ETB trigger creating a Blood token.
    let state = pass_until_prompt_or_empty_stack(state);

    let blood_id = find_blood_token(&state, ALICE);
    let blood_ability = state
        .execution()
        .copiable_program(blood_id)
        .unwrap()
        .activated
        .first()
        .expect("Blood token must have an activated ability")
        .id;
    let discard_id = object_of_card(&state, 2).id();

    // Activate Blood token: {1}, {T}, Discard a card, Sacrifice this artifact: Draw a card.
    // Previously crashed with Err(Effect(InconsistentProgram))!
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: blood_id,
            ability: blood_ability,
            granting_effect: None,
            target: None,
            objects: vec![discard_id],
            payment: pay_mana(&[(ManaType::Red, 1)]),
        },
    );
    let state = pass_until_prompt_or_empty_stack(state);

    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Graveyard(ALICE),
        "discarded card must be in graveyard"
    );
    assert!(
        state.execution().window().cards().get(blood_id).is_none(),
        "Blood token must have been sacrificed"
    );
    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Hand(ALICE),
        "activating Blood token must draw a card"
    );
}

#[test]
fn voldaren_estate_blood_token_and_kindred_vampire_mana_restriction() {
    let estate = compile_single(
        "Voldaren Estate",
        None,
        "Land",
        "{T}: Add {C}.\n{T}, Pay 1 life: Add one mana of any color. Spend this mana only to cast a Vampire spell.\n{5}, {T}: Create a Blood token. This ability costs {1} less to activate for each Vampire you control.",
        None,
    );
    let kindred_vampire = compile_single(
        "Vampire's Kiss Test",
        Some("{B}"),
        "Kindred Instant — Vampire",
        "You gain 2 life.",
        None,
    );
    let non_vampire = compile_single(
        "Dark Ritual Test",
        Some("{B}"),
        "Instant",
        "You gain 2 life.",
        None,
    );
    let discard_fodder = compile_single("Swamp", None, "Basic Land — Swamp", "{T}: Add {B}.", None);
    let draw_card = forest_program();

    // Part A: Create Blood token with Voldaren Estate and activate it without InconsistentProgram.
    {
        let state = start_game(
            vec![
                seed_card(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    estate.clone(),
                ),
                seed_card(2, ALICE, ObjectDestination::Hand, discard_fodder),
                seed_card(3, ALICE, ObjectDestination::LibraryTop, draw_card),
            ],
            &[(ALICE, ManaType::Colourless, 6)],
        );

        let estate_id = object_of_card(&state, 1).id();
        let make_blood_id = state
            .execution()
            .copiable_program(estate_id)
            .unwrap()
            .activated
            .first()
            .expect("Voldaren Estate must have Blood creation activated ability")
            .id;

        let state = submit(
            &state,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: estate_id,
                ability: make_blood_id,
                payment: pay_mana(&[(ManaType::Colourless, 5)]),
            },
        );
        let state = pass_until_prompt_or_empty_stack(state);

        let blood_id = find_blood_token(&state, ALICE);
        let blood_ability = state
            .execution()
            .copiable_program(blood_id)
            .unwrap()
            .activated
            .first()
            .expect("Blood token activated ability")
            .id;
        let discard_id = object_of_card(&state, 2).id();

        let state = submit(
            &state,
            ALICE,
            GameCommand::ActivateWithCostObjects {
                source: blood_id,
                ability: blood_ability,
                granting_effect: None,
                target: None,
                objects: vec![discard_id],
                payment: pay_mana(&[(ManaType::Colourless, 1)]),
            },
        );
        let state = pass_until_prompt_or_empty_stack(state);

        assert_eq!(
            object_of_card(&state, 3).zone(),
            ObjectZone::Hand(ALICE),
            "Voldaren Estate's Blood token must activate cleanly and draw a card"
        );
    }

    // Part B: Voldaren Estate's Vampire-only mana must allow casting a Kindred Instant — Vampire
    // (CR 205.3m / 308.2) while still rejecting a non-Vampire Instant.
    {
        let state = start_game(
            vec![
                seed_card(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    estate,
                ),
                seed_card(2, ALICE, ObjectDestination::Hand, kindred_vampire),
                seed_card(3, ALICE, ObjectDestination::Hand, non_vampire),
            ],
            &[],
        );

        let estate_id = object_of_card(&state, 1).id();
        let vampire_mana_ability = state
            .execution()
            .copiable_program(estate_id)
            .unwrap()
            .mana
            .get(1)
            .expect("Voldaren Estate must have second mana ability (Vampire-restricted)")
            .id;

        // Activate `{T}, Pay 1 life: Add one mana of any color. Spend this mana only to cast a Vampire spell.`
        let state = submit(
            &state,
            ALICE,
            GameCommand::ActivateMana {
                source: estate_id,
                ability: ManaAbilityRef::Printed(vampire_mana_ability),
            },
        );
        assert!(
            matches!(
                state.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::ManaColor(_))
            ),
            "expected ManaColor prompt for any-color mana, got {:?}",
            state.pending_decision()
        );
        let state = reply(&state, DecisionReply::ManaColor(ManaType::Black));

        let restricted_lot = state
            .execution()
            .restricted_mana()
            .keys()
            .find(|(seat, mt, _)| *seat == ALICE && *mt == ManaType::Black)
            .expect("restricted Vampire mana lot must exist")
            .2
            .clone();

        let restricted_spend = vec![RestrictedManaSpend {
            restriction: restricted_lot,
            mana_type: ManaType::Black,
            amount: 1.into(),
        }];

        // Non-Vampire instant must be REJECTED.
        let non_vampire_id = object_of_card(&state, 3).id();
        assert!(
            try_submit(
                &state,
                ALICE,
                GameCommand::CastWithResources {
                    spell: non_vampire_id,
                    target: None,
                    payment: CastingPayment {
                        mana: pay_mana(&[(ManaType::Black, 1)]),
                        restricted_mana: restricted_spend.clone(),
                        ..CastingPayment::default()
                    },
                },
            )
            .is_err(),
            "Vampire-only mana must reject non-Vampire Instant"
        );

        // Kindred Instant — Vampire must be ACCEPTED (CR 205.3m/308.2)!
        let kindred_id = object_of_card(&state, 2).id();
        let state = submit(
            &state,
            ALICE,
            GameCommand::CastWithResources {
                spell: kindred_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1)]),
                    restricted_mana: restricted_spend,
                    ..CastingPayment::default()
                },
            },
        );
        let state = pass_until_prompt_or_empty_stack(state);
        // Alice paid 1 life for Voldaren Estate (20 -> 19) and gained 2 life from Kindred Instant — Vampire (19 -> 21).
        assert_eq!(state.execution().life_total(ALICE), Some(&21.into()));
    }
}
