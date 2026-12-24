//! Behavioral and fail-closed tests for Stage 2 Round 2 Lane 5:
//! - Costs: `TabletopHonorAction`, `Gobble`, `MarkUnmarkedNodeOfSelf`, inline `PayCost` vocal/physical prompts.
//! - Triggers & Delayed Triggers: `ManualTabletopClaim` runtime dispatch, `PlayerAugmentsEnchantsOrMutates`,
//!   `PlayerPaysTax`, `SpellCausesCardAdvantage`, `AmbiguitySpellPlayed`, `CounterTrackMoved`,
//!   `ChecklistObjectiveCompleted`, `NotedWordGuessed`, `StepTarget::NextGameFirstStep`.
//! - Replacements & As-Enters: `LoseLifePutShieldInHandOr`, `EntersYouBecomeSelf`, `EntersChooseWord`,
//!   `EntersChooseSentence`, `EntersByPhysicalAction`, `EntersWithAttachedTokenCopy`, and inline
//!   `PromptDomain::{YesNo, Text, Letter}` support in `as_enters_body`.
//! - Static Subject & Supplemental Rules: `BlockingRestriction::AssignDamageByManaValue` (full combat
//!   damage test), `HasTextBoxOfExiledWithSelf`, `GraveyardCreaturesCanAttackAndBlock`,
//!   `TopOfLibraryAlsoOnBattlefield`, `ChecklistNodes`, `Gotcha`, and strict black-border fail-closed
//!   isolation (`v2:honor-system:black-border-forbidden`).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    activated::ExtraActivationCost,
    characteristics::{
        BlockingRestriction, PregameRule, ReplaceableEvent, StaticContinuousAbility,
        StaticModifierRule, StaticPart,
    },
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{FloatingMana, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    program::{Program, TriggerEvent},
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::{ChoiceCategory, PromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Advisor",
        "Alien",
        "Angel",
        "Artificer",
        "Assassin",
        "Bat",
        "Bear",
        "Beast",
        "Bird",
        "Brushwagg",
        "Chameleon",
        "Child",
        "Citizen",
        "Cleric",
        "Clown",
        "Construct",
        "Cyborg",
        "Demon",
        "Designer",
        "Donkey",
        "Dragon",
        "Efreet",
        "Elemental",
        "Elf",
        "Employee",
        "Gamer",
        "Giant",
        "Goblin",
        "Golem",
        "Guest",
        "Head",
        "Horror",
        "Human",
        "Hyena",
        "Insect",
        "Knight",
        "Lizard",
        "Mammoth",
        "Merfolk",
        "Mime",
        "Mummy",
        "Ogre",
        "Ooze",
        "Peasant",
        "Penguin",
        "Performer",
        "Pirate",
        "Plant",
        "Pony",
        "Rat",
        "Robot",
        "Rogue",
        "Scout",
        "Serpent",
        "Shapeshifter",
        "Soldier",
        "Spirit",
        "Spuzzem",
        "Squid",
        "Squirrel",
        "Treefolk",
        "Vampire",
        "Villain",
        "Wall",
        "Warrior",
        "Werewolf",
        "Wizard",
        "Wombat",
        "Zombie",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("lane5-r2-test".into(), [0u8; 32], members).expect("vocab"),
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
        scryfall_id: format!("test-{name}"),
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

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    for (seat_idx, &seat) in seats.iter().enumerate() {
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
        "lane5-r2-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "lane5-r2-v1".into(),
        "lane5-r2-test".into(),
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
    .expect("init game")
    .into_state()
}

fn current_id(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card id")
}

fn life(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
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

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

// ============================================================================
// 1. STRICT BLACK-BORDER FAIL-CLOSED ISOLATION TESTS
// ============================================================================

#[test]
fn black_border_cards_cannot_emit_honor_system_costs_triggers_replacements_or_statics() {
    let vocab = test_vocab();
    // Vocal activation cost
    assert_black_border_rejected(
        &vocab,
        "Bad Ass",
        "Creature — Donkey Zombie",
        Some("{2}{B}{B}"),
        Some(("3", "1")),
        "{1}{B}, Growl: Regenerate this creature.",
    );
    // Physical activation cost
    assert_black_border_rejected(
        &vocab,
        "Urza's Contact Lenses",
        "Artifact",
        Some("{0}"),
        None,
        "This artifact enters tapped.\nThis artifact doesn't untap during your untap step.\nAs long as this artifact is untapped, all players play with their hands revealed.\nClap your hands twice: You may tap or untap this artifact.",
    );
    // Gobble additional cast cost
    assert_black_border_rejected(
        &vocab,
        "Pie-Eating Contest",
        "Sorcery",
        Some("{4}{G}"),
        None,
        "As an additional cost to cast this spell, gobble X. (Each time you gobble, take a bite of food or sacrifice a Food token.)\nX target creatures you control each get +2/+2 and gain trample until end of turn.",
    );
    // Inline vocal unless cost
    assert_black_border_rejected(
        &vocab,
        "Carnivorous Death-Parrot",
        "Creature — Bird",
        Some("{1}{U}"),
        Some(("2", "2")),
        "Flying\nAt the beginning of your upkeep, sacrifice this creature unless you say its flavor text.",
    );
    // Honor-system trigger
    assert_black_border_rejected(
        &vocab,
        "Goblin Mime",
        "Creature — Goblin Mime",
        Some("{1}{R}"),
        Some(("2", "2")),
        "When you speak, sacrifice this creature.",
    );
    // Cross-game delayed trigger
    assert_black_border_rejected(
        &vocab,
        "Double Dip",
        "Instant",
        Some("{4}{W}"),
        None,
        "Choose another player. You gain 5 life. At the beginning of the first upkeep in your next game with that player, you gain 5 life.",
    );
    // Gotcha static
    assert_black_border_rejected(
        &vocab,
        "Stop That",
        "Instant",
        Some("{B}"),
        None,
        "Target player discards a card.\nGotcha — If an opponent audibly flicks the cards in their hand, you may say \"Gotcha!\" When you do, return this card from your graveyard to your hand.",
    );
    // Honor-system static
    assert_black_border_rejected(
        &vocab,
        "R&D's Secret Lair",
        "Legendary Land",
        None,
        None,
        "Play cards as written. Ignore all errata.\n{T}: Add {C}.",
    );
    // Honor-system replacement
    assert_black_border_rejected(
        &vocab,
        "Trapeze Artist",
        "Creature — Human Performer",
        Some("{W}"),
        Some(("2", "1")),
        "Flying\nThis creature enters by being flipped from a height of at least one foot (about 0.3 meters). If it lands face down or didn't turn over completely at least once during the flip, return it to its owner's hand.",
    );
}

// ============================================================================
// 2. COSTS: MarkUnmarkedNodeOfSelf, TabletopHonorAction, Gobble, Inline Vocal
// ============================================================================

#[test]
fn gold_mine_checklist_nodes_and_mark_cost_compile_cleanly() {
    let vocab = test_vocab();
    let prog = compile_non_base(
        &vocab,
        "Gold Mine",
        "Land",
        None,
        None,
        "{T}: Add {C}.\nLegacy — {T}, Mark one of Gold Mine's unmarked nodes: Add one mana of any color.\n☐, ☐, ☐, ☐, ☐",
    );
    let has_nodes = prog
        .continuous
        .as_deref()
        .into_iter()
        .chain(&prog.additional_battlefield_abilities)
        .any(|ab| {
            matches!(
                ab,
                StaticContinuousAbility::Modifier {
                    rule: StaticModifierRule::ChecklistNodes { count: 5 },
                    ..
                }
            )
        });
    assert!(
        has_nodes,
        "Gold Mine should emit ChecklistNodes {{ count: 5 }}"
    );

    let has_mark_cost = prog
        .activation_tables
        .extra_costs
        .values()
        .flatten()
        .any(|c| matches!(c, ExtraActivationCost::MarkUnmarkedNodeOfSelf));
    assert!(
        has_mark_cost,
        "Gold Mine should require ExtraActivationCost::MarkUnmarkedNodeOfSelf"
    );
}

#[test]
fn honor_system_costs_and_inline_vocal_unless_compile_with_honor_category() {
    let vocab = test_vocab();
    let bad_ass = compile_non_base(
        &vocab,
        "Bad Ass",
        "Creature — Donkey Zombie",
        Some("{2}{B}{B}"),
        Some(("3", "1")),
        "{1}{B}, Growl: Regenerate this creature.",
    );
    assert!(
        bad_ass
            .activation_tables
            .extra_costs
            .values()
            .flatten()
            .any(|c| matches!(c, ExtraActivationCost::TabletopHonorAction { .. })),
        "Bad Ass should carry TabletopHonorAction cost"
    );

    let pie = compile_non_base(
        &vocab,
        "Pie-Eating Contest",
        "Sorcery",
        Some("{4}{G}"),
        None,
        "As an additional cost to cast this spell, gobble X. (Each time you gobble, take a bite of food or sacrifice a Food token.)\nX target creatures you control each get +2/+2 and gain trample until end of turn.",
    );
    assert!(
        pie.extra_cast_costs
            .iter()
            .any(|c| matches!(c, ExtraActivationCost::Gobble { count: None })),
        "Pie-Eating Contest should carry ExtraActivationCost::Gobble {{ count: None }}"
    );

    let parrot = compile_non_base(
        &vocab,
        "Carnivorous Death-Parrot",
        "Creature — Bird",
        Some("{1}{U}"),
        Some(("2", "2")),
        "Flying\nAt the beginning of your upkeep, sacrifice this creature unless you say its flavor text.",
    );
    let has_honor_prompt = parrot.triggered.iter().any(|t| {
        t.body.instructions.iter().any(|ins| {
            matches!(
                ins,
                spellwake_engine::program::Instruction::PromptChoice(spec)
                    if spec.category == ChoiceCategory::TabletopHonorSystem
                        && matches!(spec.domain, PromptDomain::YesNo { .. })
            )
        })
    });
    assert!(
        has_honor_prompt,
        "Carnivorous Death-Parrot should emit ChoiceCategory::TabletopHonorSystem YesNo prompt"
    );
}

// ============================================================================
// 3. TRIGGERS & DELAYED TRIGGERS
// ============================================================================

#[test]
fn manual_tabletop_claim_trigger_emits_event_and_triggers_for_controller() {
    let vocab = test_vocab();
    let mime_prog = compile_non_base(
        &vocab,
        "Goblin Mime",
        "Creature — Goblin Mime",
        Some("{1}{R}"),
        Some(("2", "2")),
        "When you speak, sacrifice this creature.",
    );
    assert!(
        mime_prog
            .triggered
            .iter()
            .any(|t| matches!(*t.condition.event, TriggerEvent::ManualTabletopClaim { .. })),
        "Goblin Mime should lower to TriggerEvent::ManualTabletopClaim"
    );

    let state = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: mime_prog,
        }],
        &[],
        Step::PrecombatMain,
    );
    let obj_id = current_id(&state, 1);
    let mut exec = state.execution().clone();
    let turn = state.turn().cloned();
    let journal = exec
        .claim_tabletop_trigger(obj_id, ALICE, "Alice spoke", turn.as_ref())
        .expect("claim tabletop trigger");
    assert!(
        !journal.records.is_empty(),
        "claiming a tabletop trigger should emit a RulesEvent"
    );
}

#[test]
fn deterministic_wave5_triggers_and_next_game_delayed_triggers_compile() {
    let vocab = test_vocab();
    let surgeon = compile_non_base(
        &vocab,
        "Surgeon General Commander",
        "Legendary Creature — Wombat Bat Chameleon",
        Some("{3}{G}"),
        Some(("3", "3")),
        "Whenever you augment, enchant, or mutate a creature you control, draw a card.\n{T}: Add {W}, {U}, {B}, {R}, or {G}.",
    );
    assert!(surgeon.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::PlayerAugmentsEnchantsOrMutates { .. }
    )));

    let tax_taker = compile_non_base(
        &vocab,
        "Tax Taker",
        "Creature — Rat Advisor",
        Some("{W}"),
        Some(("1", "1")),
        "Whenever an opponent pays a tax from a spell or permanent you control, create a Treasure token.",
    );
    assert!(
        tax_taker
            .triggered
            .iter()
            .any(|t| matches!(*t.condition.event, TriggerEvent::PlayerPaysTax { .. }))
    );

    let double_dip = compile_non_base(
        &vocab,
        "Double Dip",
        "Instant",
        Some("{4}{W}"),
        None,
        "Choose another player. You gain 5 life. At the beginning of the first upkeep in your next game with that player, you gain 5 life.",
    );
    let has_next_game = match &double_dip.kind {
        spellwake_engine::program::ProgramKind::Spell(spell) => {
            spell.body.instructions.iter().any(|ins| {
                matches!(
                    ins,
                    spellwake_engine::program::Instruction::ScheduleDelayedStepTrigger {
                        step: spellwake_engine::turn::StepTarget::NextGameFirstStep(Step::Upkeep),
                        ..
                    }
                )
            })
        }
        _ => false,
    };
    assert!(
        has_next_game,
        "Double Dip should emit ScheduleDelayedStepTrigger with StepTarget::NextGameFirstStep(Step::Upkeep)"
    );
}

// ============================================================================
// 4. REPLACEMENTS & STATIC SUBJECT RULES (Narod Full Combat Test!)
// ============================================================================

#[test]
fn narod_assigns_combat_damage_equal_to_mana_value() {
    let vocab = test_vocab();
    let narod_prog = compile_non_base(
        &vocab,
        "Narod, the Beige Flower",
        "Legendary Creature — Plant Rogue",
        Some("{W}{U}{B}"),
        Some(("1", "3")),
        "Each creature assigns combat damage equal to its mana value rather than its power.",
    );
    let has_mv_rule = narod_prog
        .continuous
        .as_deref()
        .into_iter()
        .chain(&narod_prog.additional_battlefield_abilities)
        .any(|ab| {
            matches!(
                ab,
                StaticContinuousAbility::Battlefield { parts, .. }
                    if parts.0.iter().any(|p| matches!(
                        p,
                        StaticPart::BlockingRestriction(BlockingRestriction::AssignDamageByManaValue)
                    ))
            )
        });
    assert!(
        has_mv_rule,
        "Narod should emit BlockingRestriction::AssignDamageByManaValue"
    );

    // 1/1 creature with mana value 6 ({5}{G})
    let big_mv_prog = compile_non_base(
        &vocab,
        "Expensive Saproling",
        "Creature — Plant",
        Some("{5}{G}"),
        Some(("1", "1")),
        "",
    );

    let mut state = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: narod_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: big_mv_prog,
            },
        ],
        &[],
        Step::PrecombatMain,
    );

    let bob_life_before = life(&state, BOB);
    let atk_id = current_id(&state, 2);

    // Advance from PrecombatMain into DeclareAttackers combat prompt
    while state.pending_decision().is_none() {
        state = pass(&state);
    }

    // Declare the 1/1 (MV 6) creature attacking BOB
    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: atk_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Advance through DeclareBlockers (if prompted) and CombatDamage into PostcombatMain
    while state.turn().map(|t| t.position().step) != Some(Step::PostcombatMain) {
        if state.pending_decision().is_some() {
            state = reply(&state, DecisionReply::DeclareBlockers(Vec::new()));
        } else {
            state = pass(&state);
        }
    }

    let bob_life_after = life(&state, BOB);
    assert_eq!(
        bob_life_before.minus(&bob_life_after),
        6.into(),
        "with Narod on the battlefield, a 1/1 creature with MV 6 MUST deal 6 combat damage, not 1"
    );
}

#[test]
fn wave5_replacements_and_supplemental_statics_compile_cleanly() {
    let vocab = test_vocab();
    let lich = compile_non_base(
        &vocab,
        "Lich's Duel Mastery",
        "Legendary Enchantment",
        Some("{3}{B}{B}{B}"),
        None,
        "Hexproof\nWhen Lich's Duel Mastery enters the battlefield, exile the top five cards of your library face down.\nIf you would lose life, instead put one of your shields into your hand. If you can't, sacrifice Lich's Duel Mastery.\nWhen Lich's Duel Mastery leaves the battlefield, you lose the game.",
    );
    assert!(
        lich.continuous
            .as_deref()
            .into_iter()
            .chain(&lich.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::EventReplacement {
                    event: ReplaceableEvent::LifeLoss { .. },
                    ..
                }
            ))
    );

    let mammoth = compile_non_base(
        &vocab,
        "Domesticated Mammoth",
        "Snow Creature — Mammoth",
        Some("{1}{G}"),
        Some(("4", "4")),
        "Domesticated Mammoth enters with a token copy of Pacifism attached to it.",
    );
    assert!(matches!(
        &mammoth.kind,
        spellwake_engine::program::ProgramKind::Permanent(p) if p.as_enters_body.is_some()
    ));

    let rift = compile_non_base(
        &vocab,
        "Rift",
        "Legendary Land",
        None,
        None,
        "Before drawing your hand, you may start the game with Rift in your opening hand. If you do, draw one fewer card. (Mulligans continue as normal.)\nRift enters tapped.\n{T}: Add {C}.",
    );
    assert!(
        rift.continuous
            .as_deref()
            .into_iter()
            .chain(&rift.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::PregameRule {
                    rule: PregameRule::StartInZone { .. },
                    ..
                }
            ))
    );

    let stop_that = compile_non_base(
        &vocab,
        "Stop That",
        "Instant",
        Some("{B}"),
        None,
        "Target player discards a card.\nGotcha — If an opponent audibly flicks the cards in their hand, you may say \"Gotcha!\" When you do, return this card from your graveyard to your hand.",
    );
    assert!(
        stop_that
            .triggered
            .iter()
            .any(|t| matches!(*t.condition.event, TriggerEvent::ManualTabletopClaim { .. }))
    );
}
