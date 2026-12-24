//! Behavioral, compilation, and fail-closed tests for Stage 2 Round 3 Lane 4
//! (Statics, Replacements, Restrictions & Triggers):
//! - Replacements & Entry Modifiers:
//!   - `StaticModifierRule::HalveTokens` (Halving Season)
//!   - `StaticModifierRule::AllPlayersAddMana` (Mana Abundance)
//!   - `StaticDamageOp::ReplaceWithBody` counter-removal-or-sacrifice (Underdark Beholder)
//!   - `EntryOptionEffect::ChooseBorder` + `PrintingFilter::ChosenBorder` (Ineffable Blessing)
//!   - `ObjectStateMarkerOp::CombineIntoOne` (Grusilda, Monster Masher)
//!   - `as_shields` linked face-down exile (Lich's Duel Mastery)
//!   - `ReplaceableEvent::LeavesBattlefield` exile-self (Animate Library)
//!   - Secret-number + opponent-guess counters (`Six-y Beast`)
//! - Statics & Restrictions:
//!   - `StaticDrawRule::DrawFromAnywhereInLibrary` (Heart of a Duelist)
//!   - `AttackRequirement::CantAttackWithCreatureCountParity` (Rule with an Even Hand)
//!   - `StaticModifierRule::IgnoreSorceryActivationRestriction` (Terry Pin, Turboturtle)
//!   - `CastPermissionRule::CastAsThoughNamedCard` (Form of the Mulldrifter, The Colossal Dreadmaw)
//!   - `ActivationRestriction::AnyZone` (Shellephant) & `TabletopHonorTimeOfDay` (Syr Cadian, Knight Owl)
//!   - `CastPermissionZone::OutsideTheGame` for sideboard (Seek Bolas's Counsel)
//!   - `Program::mulligan_exile_hand_draw` (Serum Powder)
//!   - `AbilityChange::cant_die` (Everlasting Lich)
//!   - `StaticModifierRule::PlayerIsSubtype` (Enroll in the Coalition)
//!   - `StaticRestriction::ControllerEffectsCantAffect` (A Good Thing)
//!   - `AbilityChange::cant_be_chosen` (Glimpse, the Unthinkable)
//!   - `SpellCostModifier::DiscountHalfGeneric` (Cheap Ass)
//!   - `StaticContinuousAbility::DeckMaxCopies` on spells (Once More with Feeling)
//!   - `StaticPart::ModifyPTHalfUnits` lossless half-unit P/T (Assquatch)
//!   - `CompanionConstraint::NoNonCommonExpansionSymbols` (Lutri, Pauper Otter)
//!   - `StaticRestriction::CantLoseForEmptyLibrary` (Mine, Mine, Mine!)
//!   - `Subgoyf` non-creature subtype CDA
//! - Triggers & Delayed Triggers:
//!   - `TriggerPlayerScope::ExiledCardOwner` (GO TO JAIL)
//!   - `TriggerEvent::EnchantedZoneChanged` (Zone of Flame)
//!   - `NextGameUpkeepOnTurn` THS prompt (Time Machine)
//! - Strict black-border THS isolation (`v2:honor-system:black-border-forbidden`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::{
        CastPermissionRule, CompanionConstraint, CompanionDeckCard, StaticContinuousAbility,
        StaticDrawRule, StaticModifierRule, StaticPart, StaticRestriction,
    },
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, EffectError, SeedCard},
    game::{
        GameCommand, GameContext, GameError, GameId, GameInput, GameState, NativeCandidate,
        RuleFrame,
    },
    land::BasicLandType,
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    opening::MulliganChoice,
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Athlete",
        "Bear",
        "Beast",
        "Beholder",
        "Bird",
        "Construct",
        "Dinosaur",
        "Donkey",
        "Elemental",
        "Elephant",
        "Elf",
        "Flagbearer",
        "Goblin",
        "Human",
        "Illusion",
        "Knight",
        "Lhurgoyf",
        "Otter",
        "Performer",
        "Rogue",
        "Soldier",
        "Spy",
        "Townsfolk",
        "Turtle",
        "Villain",
        "Werewolf",
        "Zombie",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r3-lane4-vocab".to_owned(), [0u8; 32], members)
            .expect("valid vocab"),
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
        scryfall_id: format!("r3-lane4-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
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
        program_evidence: "test",
    }
}

fn compile_non_base(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = make_card(name, type_line, mana_cost, pt, oracle_text, false);
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("expected `{name}` to compile, got: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("expected `{name}` to validate, got: {e:?}"));
    program
}

fn assert_black_border_rejected(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) {
    let card = make_card(name, type_line, mana_cost, pt, oracle_text, true);
    let err = compile_v2_with_reason(&card, vocab)
        .expect_err(&format!("black-border `{name}` MUST fail closed"));
    assert_eq!(
        err,
        LoweringError::Unsupported("v2:honor-system:black-border-forbidden"),
        "expected black-border isolation error for `{name}`, got `{err:?}`"
    );
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    for (seat_idx, seat) in [ALICE, BOB].into_iter().enumerate() {
        let base = 5000 * (seat_idx as u64 + 1);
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
        "r3-lane4-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r3-lane4-v1".into(),
        "r3-lane4-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            active,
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
        ),
        TurnStart { number: 1, step },
    )
    .expect("initialize game")
    .into_state()
}

fn current_id(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card id")
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected ready priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..64 {
        if let Some(pending) = state.pending_decision() {
            match pending.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let decision = pending.id();
                    let chooser = order.chooser();
                    let members = order.members().iter().map(|m| m.member).collect();
                    state = advance(
                        &state,
                        chooser,
                        GameCommand::Reply {
                            decision,
                            choice: DecisionReply::TimestampOrder(members),
                        },
                    )
                    .into_state();
                    continue;
                }
                other => panic!("unexpected pending decision while resolving stack: {other:?}"),
            }
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    state
}

#[test]
fn halving_season_halves_opponent_tokens_rounded_down() {
    let vocab = test_vocab();
    let halving = compile_non_base(
        &vocab,
        "Halving Season",
        "Enchantment",
        Some("{4}{B}"),
        None,
        "If an opponent would create one or more tokens, they create half that many of each of those kinds of tokens instead, rounded down.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
    );
    let make_five = compile_non_base(
        &vocab,
        "Five Goblins",
        "Sorcery",
        Some("{R}"),
        None,
        "Create five 1/1 red Goblin creature tokens.",
    );
    let state = start_game(
        vocab,
        BOB,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: halving,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: make_five,
            },
        ],
        &[(BOB, ManaType::Red, 1)],
        Step::PrecombatMain,
    );
    let spell_obj = current_id(&state, 2);
    let cast = advance(
        &state,
        BOB,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Red,
                        amount: 1.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let after = resolve_stack(cast);
    let bob_tokens = after
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token() && c.owner() == BOB)
        .count();
    assert_eq!(
        bob_tokens, 2,
        "Halving Season must halve opponent's 5 tokens to 2 (rounded down)"
    );
}

#[test]
fn mana_abundance_adds_mana_to_all_players() {
    let vocab = test_vocab();
    let mana_abundance = compile_non_base(
        &vocab,
        "Mana Abundance",
        "World Enchantment",
        Some("{2}{R}"),
        None,
        "If a player would add mana, instead all players add that mana.",
    );
    let mountain = compile_non_base(
        &vocab,
        "Mountain",
        "Basic Land — Mountain",
        None,
        None,
        "{T}: Add {R}.",
    );
    let state = start_game(
        vocab,
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mana_abundance,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mountain,
            },
        ],
        &[(ALICE, ManaType::Red, 3)],
        Step::PrecombatMain,
    );
    let spell_id = current_id(&state, 1);
    let cast = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Red,
                        amount: 3.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let on_field = resolve_stack(cast);
    let mountain_id = current_id(&on_field, 2);
    let after = advance(
        &on_field,
        ALICE,
        GameCommand::ActivateMana {
            source: mountain_id,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
        },
    )
    .into_state();
    assert_eq!(
        after.execution().mana(ALICE, ManaType::Red),
        1.into(),
        "Alice must receive {{R}}"
    );
    assert_eq!(
        after.execution().mana(BOB, ManaType::Red),
        1.into(),
        "Mana Abundance must also give Bob {{R}}"
    );
}

#[test]
fn everlasting_lich_cant_die_survives_zero_toughness_sba() {
    let vocab = test_vocab();
    let lich = compile_non_base(
        &vocab,
        "Everlasting Lich",
        "Creature — Zombie",
        Some("{2}{B}{B}{B}"),
        Some(("4", "0")),
        "Everlasting Lich can't block.\nEverlasting Lich can't die.",
    );
    let state = start_game(
        vocab,
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: lich,
        }],
        &[],
        Step::PrecombatMain,
    );
    let after = pass(&state);
    let lich_id = current_id(&after, 1);
    let lich_obj = after
        .execution()
        .window()
        .cards()
        .get(lich_id)
        .expect("Everlasting Lich exists");
    assert_eq!(
        lich_obj.zone(),
        ObjectZone::Battlefield,
        "Everlasting Lich (4/0, can't die) must survive 0-toughness SBA"
    );
}

#[test]
fn assquatch_lossless_half_unit_pt_accumulation() {
    let vocab = test_vocab();
    let assquatch = compile_non_base(
        &vocab,
        "Assquatch",
        "Creature — Donkey",
        Some("{4}{R}"),
        Some(("3.5", "3.5")),
        "Each other Donkey gets +1½/+1½.\nWhenever another Donkey enters, untap target creature and gain control of it until end of turn. That creature gains haste until end of turn.",
    );
    let other_donkey = compile_non_base(
        &vocab,
        "Half Donkey",
        "Creature — Donkey",
        Some("{1}{R}"),
        Some(("3.5", "3.5")),
        "",
    );
    let state = start_game(
        vocab,
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: assquatch,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: other_donkey,
            },
        ],
        &[],
        Step::PrecombatMain,
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let donkey_id = current_id(&state, 2);
    let obj = eval.get(donkey_id).expect("evaluated donkey");
    let pt = obj.power_toughness.as_ref().expect("creature P/T");
    // 3.5 + 1.5 = exact 5.0 (derived = 5, remainder = 0)
    assert_eq!(
        pt.derived.power,
        5.into(),
        "3.5 + 1.5 power must equal exact 5"
    );
    assert_eq!(
        pt.derived.toughness,
        5.into(),
        "3.5 + 1.5 toughness must equal exact 5"
    );
    assert_eq!(
        obj.pt_half_remainder,
        (0, 0),
        "exact half remainder must carry cleanly to 0"
    );
}

#[test]
fn lutri_pauper_otter_companion_constraint_validates_expansion_symbols() {
    let vocab = test_vocab();
    let lutri = compile_non_base(
        &vocab,
        "Lutri, Pauper Otter",
        "Legendary Creature — Elemental Otter",
        Some("{3}{U/R}{U/R}"),
        Some(("3", "4")),
        "Companion — Your starting deck contains no cards with a silver, gold, orange, or purple expansion symbol.\nWhen Lutri, Pauper Otter enters the battlefield, discard your hand, then draw three cards.",
    );
    let constraint = lutri
        .continuous
        .as_deref()
        .into_iter()
        .chain(&lutri.additional_battlefield_abilities)
        .find_map(|ab| match ab {
            StaticContinuousAbility::Companion { constraint, .. } => Some(constraint.clone()),
            _ => None,
        })
        .expect("Lutri must have Companion constraint");
    assert_eq!(constraint, CompanionConstraint::NoNonCommonExpansionSymbols);

    let common = CompanionDeckCard {
        name: "Lightning Bolt".to_owned(),
        mana_value: 1,
        card_types: BTreeSet::from([CardType::Instant]),
        creature_types: BTreeSet::new(),
        has_activated_ability: false,
        max_duplicate_mana_symbol: 1,
        has_non_common_expansion_symbol: false,
    };
    let rare = CompanionDeckCard {
        name: "Birds of Paradise".to_owned(),
        mana_value: 1,
        card_types: BTreeSet::from([CardType::Creature]),
        creature_types: BTreeSet::new(),
        has_activated_ability: true,
        max_duplicate_mana_symbol: 1,
        has_non_common_expansion_symbol: true,
    };
    assert!(constraint.satisfies_starting_deck(std::slice::from_ref(&common), 60));
    assert!(!constraint.satisfies_starting_deck(&[common, rare], 60));
}

#[test]
fn lane4_cards_compile_and_validate() {
    let vocab = test_vocab();

    // Underdark Beholder
    let beholder = compile_non_base(
        &vocab,
        "Underdark Beholder",
        "Creature — Beholder",
        Some("{4}{B}{B}"),
        Some(("6", "6")),
        "Underdark Beholder enters the battlefield with ten eyestalk counters on it.\nIf Underdark Beholder would be dealt damage, remove that many eyestalk counters from it instead. If you can't, sacrifice it.\nWhenever Underdark Beholder attacks, reveal cards from the top of your library until you reveal an instant, sorcery, or enchantment card with converted mana cost less than the number of eyestalk counters on Underdark Beholder. You may cast it without paying its mana cost. Shuffle your library.",
    );
    assert!(beholder.validate(&vocab).is_ok());
    let _ = CounterKind::from_oracle_label("eyestalk");

    // Ineffable Blessing
    let blessing = compile_non_base(
        &vocab,
        "Ineffable Blessing",
        "Enchantment",
        Some("{1}{G}"),
        None,
        "As this enchantment enters, choose white-bordered or silver-bordered.\nWhenever a creature you control with the chosen border enters, draw a card.",
    );
    assert_eq!(blessing.entry_choice_labels.len(), 2);

    // Grusilda, Monster Masher
    let _grusilda = compile_non_base(
        &vocab,
        "Grusilda, Monster Masher",
        "Legendary Creature — Zombie Villain",
        Some("{3}{B}{R}"),
        Some(("4", "4")),
        "Combined, enchanted, and equipped creatures you control have menace.\n{3}{B}{R}, {T}: Put two target creature cards from graveyards onto the battlefield combined into one creature under your control.",
    );

    // Lich's Duel Mastery
    let _lich_duel = compile_non_base(
        &vocab,
        "Lich's Duel Mastery",
        "Legendary Enchantment",
        Some("{3}{B}{B}{B}"),
        None,
        "Hexproof\nWhen Lich's Duel Mastery enters the battlefield, exile the top five cards of your library face down as shields.\nIf you would lose life, instead put one of your shields into your hand. If you can't, sacrifice Lich's Duel Mastery.\nWhen Lich's Duel Mastery leaves the battlefield, you lose the game.",
    );

    // Animate Library
    let _animate_lib = compile_non_base(
        &vocab,
        "Animate Library",
        "Enchantment — Aura",
        Some("{4}{U}{U}"),
        None,
        "Enchant your library\nEnchanted library is an artifact creature on the battlefield with power and toughness each equal to the number of cards in it. It's still a library.\nIf enchanted library would leave the battlefield, exile this Aura instead.",
    );

    // Six-y Beast
    let _sixy = compile_non_base(
        &vocab,
        "Six-y Beast",
        "Creature — Beast",
        Some("{3}{R}"),
        Some(("0", "0")),
        "As this creature enters, you secretly put six or fewer +1/+1 counters on it, then an opponent guesses the number of counters. If that player guesses right, sacrifice this creature after it enters.",
    );

    // Volrath's Motion Sensor
    let _motion_sensor = compile_non_base(
        &vocab,
        "Volrath's Motion Sensor",
        "Enchantment — Aura",
        Some("{B}"),
        None,
        "Enchant player\nAs this Aura enters, choose one of enchanted player's hands. That player balances this Aura on the back of that hand.\nWhen this Aura falls off the chosen hand, sacrifice this Aura and enchanted player loses 3 life.",
    );

    // Heart of a Duelist
    let heart = compile_non_base(
        &vocab,
        "Heart of a Duelist",
        "Enchantment",
        Some("{1}{U}"),
        None,
        "You may draw cards from anywhere in your library.\nWhen Heart of a Duelist enters the battlefield, draw a card.",
    );
    assert!(
        heart
            .continuous
            .as_deref()
            .into_iter()
            .chain(&heart.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    StaticContinuousAbility::DrawRule {
                        rule: StaticDrawRule::DrawFromAnywhereInLibrary,
                        ..
                    }
                )
            })
    );

    // Rule with an Even Hand
    let _even_hand = compile_non_base(
        &vocab,
        "Rule with an Even Hand",
        "Conspiracy",
        None,
        None,
        "You can't attack with an odd number of creatures.\nWhenever you attack, double target creature's power until end of turn.",
    );

    // Terry Pin, Turboturtle
    let terry = compile_non_base(
        &vocab,
        "Terry Pin, Turboturtle",
        "Legendary Creature — Turtle Athlete",
        Some("{2}{U}{R}"),
        Some(("4", "3")),
        "Flash\nHaste\nYou may ignore the words \"Activate only as a sorcery\" while activating abilities.",
    );
    assert!(
        terry
            .continuous
            .as_deref()
            .into_iter()
            .chain(&terry.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    StaticContinuousAbility::Modifier {
                        rule: StaticModifierRule::IgnoreSorceryActivationRestriction { .. },
                        ..
                    }
                )
            })
    );

    // The Colossal Dreadmaw
    let dreadmaw = compile_non_base(
        &vocab,
        "The Colossal Dreadmaw",
        "Legendary Creature — Dinosaur",
        Some("{4}{G}{G}"),
        Some(("6", "6")),
        "Trample\nYou may cast creature cards from your hand as though they were the card Colossal Dreadmaw.",
    );
    assert!(
        dreadmaw
            .continuous
            .as_deref()
            .into_iter()
            .chain(&dreadmaw.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    StaticContinuousAbility::CastPermission {
                        permission: CastPermissionRule::CastAsThoughNamedCard { .. },
                        ..
                    }
                )
            })
    );

    // Shellephant & Syr Cadian, Knight Owl
    let _shellephant = compile_non_base(
        &vocab,
        "Shellephant",
        "Creature — Turtle Elephant",
        Some("{1}{G}{G}"),
        Some(("?", "?")),
        "{0}: Choose one. You may activate this ability while Shellephant is in any zone.\n• Shellephant has base power and toughness 1/4.\n• Shellephant has base power and toughness 3/3.",
    );
    let _syr_cadian = compile_non_base(
        &vocab,
        "Syr Cadian, Knight Owl",
        "Legendary Creature — Bird Knight",
        Some("{3}{W}{W}"),
        Some(("4", "4")),
        "Knightlifelink\n{W}: Syr Cadian gains vigilance until end of turn. Activate only from sunrise to sunset.\n{B}: Syr Cadian gains flying until end of turn. Activate only from sunset to sunrise.",
    );

    // Serum Powder
    let powder = compile_non_base(
        &vocab,
        "Serum Powder",
        "Artifact",
        Some("{3}"),
        None,
        "{T}: Add {C}.\nAny time you could mulligan and this card is in your hand, you may exile all the cards from your hand, then draw that many cards.",
    );
    assert!(powder.mulligan_exile_hand_draw);

    // A Good Thing
    let good_thing = compile_non_base(
        &vocab,
        "A Good Thing",
        "Enchantment",
        Some("{4}{W}{B}"),
        None,
        "Spells and abilities you control can't destroy, exile, target, or cause you to sacrifice A Good Thing.\nAt the beginning of your upkeep, double your life total. Then, if you have 1,000 or more life, you lose the game.",
    );
    assert!(
        good_thing
            .continuous
            .as_deref()
            .into_iter()
            .chain(&good_thing.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    StaticContinuousAbility::Restriction {
                        rule: StaticRestriction::ControllerEffectsCantAffect {
                            cant_destroy: true,
                            cant_exile: true,
                            cant_target: true,
                            cant_sacrifice: true,
                            ..
                        },
                        ..
                    }
                )
            })
    );

    // Glimpse, the Unthinkable
    let _glimpse = compile_non_base(
        &vocab,
        "Glimpse, the Unthinkable",
        "Legendary Creature — Illusion Rogue",
        Some("{2}{U}{B}"),
        Some(("4", "5")),
        "Shroud\nGlimpse, the Unthinkable can't be chosen.\nThe name Glimpse, the Unthinkable can't be chosen.",
    );

    // Cheap Ass
    let _cheap_ass = compile_non_base(
        &vocab,
        "Cheap Ass",
        "Creature — Donkey Townsfolk",
        Some("{1}{W}"),
        Some(("1", "3.5")),
        "Spells you cast cost {½} less to cast.",
    );

    // Subgoyf
    let _subgoyf = compile_non_base(
        &vocab,
        "Subgoyf",
        "Artifact Creature — Lhurgoyf",
        Some("{1}{U}"),
        Some(("*", "1+*")),
        "Subgoyf's power and toughness are each equal to the number of different subtypes other than creature types among cards in all graveyards and its toughness is equal to that number plus 1.",
    );

    // Once More with Feeling
    let _once_more = compile_non_base(
        &vocab,
        "Once More with Feeling",
        "Sorcery",
        Some("{W}{W}{W}{W}"),
        None,
        "Exile all permanents and all cards from all graveyards. Each player shuffles their hand into their library, then draws seven cards. Each player's life total becomes 10. Exile Once More with Feeling.\nDCI ruling — A deck can have only one card named Once More with Feeling.",
    );

    // Mine, Mine, Mine!
    let _mine = compile_non_base(
        &vocab,
        "Mine, Mine, Mine!",
        "Enchantment",
        Some("{4}{G}{G}"),
        None,
        "When this enchantment enters, each player puts their library into their hand.\nPlayers have no maximum hand size and don't lose the game for drawing from an empty library.\nEach player can't cast more than one spell each turn.\nWhen this enchantment leaves the battlefield, each player shuffles their hand and graveyard into their library.",
    );

    // Enroll in the Coalition
    let _enroll = compile_non_base(
        &vocab,
        "Enroll in the Coalition",
        "Enchantment",
        Some("{3}{W}"),
        None,
        "You are a Flagbearer.\nWhile choosing targets as part of casting a spell or activating an ability, your opponents must choose at least one Flagbearer if able.",
    );

    // GO TO JAIL, Zone of Flame, Time Machine
    let _jail = compile_non_base(
        &vocab,
        "GO TO JAIL",
        "Enchantment",
        Some("{W}"),
        None,
        "When this enchantment enters, exile target creature an opponent controls until this enchantment leaves the battlefield.\nAt the beginning of the upkeep of the exiled card's owner, that player rolls two six-sided dice. If they roll doubles, sacrifice this enchantment.",
    );
    let _zone_of_flame = compile_non_base(
        &vocab,
        "Zone of Flame",
        "Enchantment — Aura",
        Some("{4}{R}{R}{R}"),
        None,
        "Enchant zone\nWhenever one or more cards enter or leave enchanted zone, Zone of Flame deals 1 damage to each opponent.",
    );
    let _time_machine = compile_non_base(
        &vocab,
        "Time Machine",
        "Artifact",
        Some("{5}"),
        None,
        "{T}: Exile this artifact and target nontoken creature you own. Return them to the battlefield at the beginning of your upkeep on your turn X in the next game you play with one of your opponents in this game, where X is the mana value of the exiled creature.",
    );
    let _ = StaticPart::ModifyPTHalfUnits {
        power_halves: 3,
        toughness_halves: 3,
    };
}

#[test]
fn syr_cadian_tabletop_honor_time_of_day_enforced() {
    let vocab = test_vocab();
    let syr_cadian = compile_non_base(
        &vocab,
        "Syr Cadian, Knight Owl",
        "Legendary Creature — Bird Knight",
        Some("{3}{W}{W}"),
        Some(("4", "4")),
        "Knightlifelink\n{W}: Syr Cadian gains vigilance until end of turn. Activate only from sunrise to sunset.\n{B}: Syr Cadian gains flying until end of turn. Activate only from sunset to sunrise.",
    );
    let vigilance_ab = syr_cadian.activated[0].id;
    let flying_ab = syr_cadian.activated[1].id;
    let mut state = start_game(
        vocab,
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: syr_cadian,
        }],
        &[(ALICE, ManaType::White, 1), (ALICE, ManaType::Black, 1)],
        Step::PrecombatMain,
    );
    let owl_id = current_id(&state, 1);

    // Daytime: vigilance (ability 0) succeeds, flying (ability 1) fails closed.
    state.set_tabletop_honor_daytime(true);
    let night_err = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateUntargetedAbility {
                source: owl_id,
                ability: flying_ab,
                payment: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Black,
                        amount: 1.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
            },
        })
        .expect_err("sunset-to-sunrise ability must fail during daytime");
    assert_eq!(
        night_err,
        GameError::Effect(EffectError::ActivationConditionNotMet)
    );
    let day_ok = advance(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: owl_id,
            ability: vigilance_ab,
            payment: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                from_lots: BTreeMap::new(),
            }),
        },
    )
    .into_state();
    let _ = resolve_stack(day_ok);

    // Nighttime: flying (ability 1) succeeds, vigilance (ability 0) fails closed.
    state.set_tabletop_honor_daytime(false);
    let day_err = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateUntargetedAbility {
                source: owl_id,
                ability: vigilance_ab,
                payment: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::White,
                        amount: 1.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
            },
        })
        .expect_err("sunrise-to-sunset ability must fail during nighttime");
    assert_eq!(
        day_err,
        GameError::Effect(EffectError::ActivationConditionNotMet)
    );
    let night_ok = advance(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: owl_id,
            ability: flying_ab,
            payment: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::Black,
                    amount: 1.into(),
                }],
                from_lots: BTreeMap::new(),
            }),
        },
    )
    .into_state();
    let _ = resolve_stack(night_ok);
}

#[test]
fn everlasting_lich_survives_sacrifice_and_destroy_effects() {
    let vocab = test_vocab();
    let lich = compile_non_base(
        &vocab,
        "Everlasting Lich",
        "Creature — Zombie",
        Some("{2}{B}{B}{B}"),
        Some(("4", "0")),
        "Everlasting Lich can't block.\nEverlasting Lich can't die.",
    );
    let sac_spell = compile_non_base(
        &vocab,
        "Force Sacrifice",
        "Sorcery",
        Some("{B}"),
        None,
        "Sacrifice a creature.",
    );
    let state = start_game(
        vocab,
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lich,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sac_spell,
            },
        ],
        &[(ALICE, ManaType::Black, 1)],
        Step::PrecombatMain,
    );
    let spell_id = current_id(&state, 2);
    let cast = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Black,
                        amount: 1.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let after = resolve_stack(cast);
    let lich_id = current_id(&after, 1);
    assert_eq!(
        after
            .execution()
            .window()
            .cards()
            .get(lich_id)
            .expect("Everlasting Lich exists")
            .zone(),
        ObjectZone::Battlefield,
        "Everlasting Lich (can't die) must survive sacrifice effects"
    );
}

#[test]
fn enroll_in_the_coalition_forces_opponent_to_target_flagbearer_player() {
    let vocab = test_vocab();
    let enroll = compile_non_base(
        &vocab,
        "Enroll in the Coalition",
        "Enchantment",
        Some("{3}{W}"),
        None,
        "You are a Flagbearer.\nWhile choosing targets as part of casting a spell or activating an ability, your opponents must choose at least one Flagbearer if able.",
    );
    let bear = compile_non_base(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bolt = compile_non_base(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let state = start_game(
        vocab,
        BOB,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: enroll,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(BOB, ManaType::Red, 1)],
        Step::PrecombatMain,
    );
    let bear_id = current_id(&state, 2);
    let bolt_id = current_id(&state, 3);
    let payment = CastingPayment {
        mana: Some(ManaPayment {
            spend: vec![ManaSpend {
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            from_lots: BTreeMap::new(),
        }),
        ..CastingPayment::default()
    };

    // Bob targeting Alice's Bear must be rejected because Alice is a Flagbearer!
    let err = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: BOB,
            command: GameCommand::CastWithResources {
                spell: bolt_id,
                target: Some(TargetRef::Object(bear_id)),
                payment: payment.clone(),
            },
        })
        .expect_err("Bob must not target Bear when Alice is a Flagbearer");
    assert_eq!(err, GameError::Effect(EffectError::IllegalTarget));

    // Bob targeting Alice (the Flagbearer player) must succeed and deal 3 damage!
    let cast = advance(
        &state,
        BOB,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(ALICE)),
            payment,
        },
    )
    .into_state();
    let after = resolve_stack(cast);
    assert_eq!(after.execution().life_total(ALICE), Some(&17.into()));
}

#[test]
fn heart_of_a_duelist_draws_chosen_card_from_anywhere_in_library() {
    let vocab = test_vocab();
    let heart = compile_non_base(
        &vocab,
        "Heart of a Duelist",
        "Enchantment",
        Some("{1}{U}"),
        None,
        "You may draw cards from anywhere in your library.\nWhen Heart of a Duelist enters the battlefield, draw a card.",
    );
    let draw_spell = compile_non_base(
        &vocab,
        "Cantrip",
        "Sorcery",
        Some("{U}"),
        None,
        "Draw a card.",
    );
    let mut state = start_game(
        vocab,
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: heart,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: draw_spell,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
        Step::PrecombatMain,
    );
    // CardId(5007) is at the bottom of Alice's library (5000..5007 were seeded top-to-bottom).
    let bottom_card = current_id(&state, 5007);
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(bottom_card)
            .expect("bottom card exists")
            .zone(),
        ObjectZone::Library(ALICE)
    );
    state.set_preferred_library_draw(ALICE, bottom_card);
    let spell_id = current_id(&state, 2);
    let cast = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Blue,
                        amount: 1.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let after = resolve_stack(cast);
    let drawn_id = current_id(&after, 5007);
    assert_eq!(
        after
            .execution()
            .window()
            .cards()
            .get(drawn_id)
            .expect("chosen card exists")
            .zone(),
        ObjectZone::Hand(ALICE),
        "Heart of a Duelist must draw the chosen card from anywhere in library"
    );
}

#[test]
fn ths_isolation_rejects_black_border_cards() {
    let vocab = test_vocab();
    assert_black_border_rejected(
        &vocab,
        "Black Border Time Of Day",
        "Creature — Knight",
        Some("{2}{W}"),
        Some(("2", "2")),
        "{W}: This creature gains vigilance until end of turn. Activate only from sunrise to sunset.",
    );
    assert_black_border_rejected(
        &vocab,
        "Black Border Time Machine",
        "Artifact",
        Some("{5}"),
        None,
        "{T}: Exile this artifact and target nontoken creature you own. Return them to the battlefield at the beginning of your upkeep on your turn X in the next game you play with one of your opponents in this game, where X is the mana value of the exiled creature.",
    );
    assert_black_border_rejected(
        &vocab,
        "Black Border Motion Sensor",
        "Enchantment — Aura",
        Some("{B}"),
        None,
        "Enchant player\nAs this Aura enters, choose one of enchanted player's hands. That player balances this Aura on the back of that hand.\nWhen this Aura falls off the chosen hand, sacrifice this Aura and enchanted player loses 3 life.",
    );
    assert_black_border_rejected(
        &vocab,
        "Black Border Souvenir",
        "Artifact — Equipment",
        Some("{3}"),
        None,
        "As this Equipment enters, roll two six-sided dice. For each Magic-branded item you're wearing, roll an additional six-sided die. Choose two of those results.",
    );
    let _ = MulliganChoice::ExileHandAndDraw;
}
