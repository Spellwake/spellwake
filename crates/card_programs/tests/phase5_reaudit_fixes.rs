//! Live `GameState` E2E regression suite for the Stage 3 re-audit runtime crash fixes
//! and systemic Comprehensive Rules semantic fixes.
//!
//! Runtime crash fixes verified live:
//! 1. `Gray Merchant of Asphodel`: non-LifeChange trigger `LifeLostThisWay` uses actual total life lost.
//! 2. `Harsh Mercy`, `Patriarch's Bidding`, `Grave Sifter`: `ForEachPlayerQuery` creature-type loops
//!    with both per-player in-loop semantics and post-loop union semantics.
//! 3. `Trigger Happy`: `TriggeredAbilityCount` live evaluation and clean CR 608.2b no-op on 0 triggers.
//! 4. `Staff of the Letter Magus`: `PromptDomain::Letter` interactive `as_enters_body` choice + trigger.
//! 5. `Nameless Race`: opponents' battlefield + graveyard cap + `as_enters` life payment + `*/*` CDA.
//!
//! Systemic CR semantic fixes verified live:
//! 6. `Disciple of Freyalise // Garden of Freyalise` (MDFC bolt lands): paying 3 life deducts life & enters untapped.
//! 7. `Lively Dirge` (total mana value selection cap): rejects MV sum > 4, accepts MV sum <= 4.
//! 8. `Black Cat, Cunning Thief` (impulse exile + bottom the rest): grants play permission to exiled cards.
//! 9. `Ulamog, the Ceaseless Hunger` (defending player anaphora): exiles defending player's top 20 cards.
//! 10. `Stitcher's Graft` (`BecomesUnattached` host tracking): sacrifices the previously equipped creature.
//! 11. `Painbringer` (exiled-cost `ExiledThisWay`): gives `-X/-X` equal to cards exiled as cost.
//! 12. `Lotus Vale` (interactive `as_enters_body` on land plays): prompts land sacrifice or redirects to graveyard.
//! 13. `Malicious Malfunction` (CR 614.6 dynamic die-exile): exiles creatures entering later the same turn.
//! 14. `Destructive Tampering` (CR 611.2c dynamic blocking restriction): blocks creatures entering later the same turn.
//! 15. `Shielding Plax` (CR 109.5 Aura opponent targeting): protects from Aura controller's opponents, not Aura controller.
//! 16. `Rejoin the Fight` (`NOT_ALREADY_CHOSEN` isolation): freshly milled creatures remain legal choices.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, BlockDeclaration, CombatRules},
    effects::{DecisionReply, EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    land::EntryChoice,
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Bear",
        "Beast",
        "Bird",
        "Druid",
        "Eldrazi",
        "Elemental",
        "Elf",
        "Goblin",
        "Human",
        "Minion",
        "Rogue",
        "Villain",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("phase5-reaudit-fixes".into(), [51u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000051".to_string()),
        name: name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: name.to_string(),
            type_line: Some(type_line.to_string()),
            oracle_text: Some(oracle_text.to_string()),
            mana_cost: mana_cost.map(str::to_string),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "phase5-reaudit-fixes",
    };
    let prog = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    prog
}

type FaceSpec<'a> = (
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<(&'a str, &'a str)>,
    &'a str,
);

fn compile_two_face(
    vocab: &CreatureTypeVocabulary,
    full_name: &str,
    layout: &str,
    f0: FaceSpec<'_>,
    f1: FaceSpec<'_>,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000052".to_string()),
        name: full_name.to_string(),
        layout: layout.to_string(),
        faces: vec![
            CatalogFace {
                name: f0.0.to_string(),
                type_line: Some(f0.1.to_string()),
                mana_cost: f0.2.map(str::to_string),
                power: f0.3.map(|(p, _)| p.to_string()),
                toughness: f0.3.map(|(_, t)| t.to_string()),
                oracle_text: Some(f0.4.to_string()),
                color_indicator: None,
            },
            CatalogFace {
                name: f1.0.to_string(),
                type_line: Some(f1.1.to_string()),
                mana_cost: f1.2.map(str::to_string),
                power: f1.3.map(|(p, _)| p.to_string()),
                toughness: f1.3.map(|(_, t)| t.to_string()),
                oracle_text: Some(f1.4.to_string()),
                color_indicator: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "phase5-reaudit-fixes",
    };
    let prog = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {full_name}: {e:?}"));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {full_name}: {e:?}"));
    prog
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(10_000 * (idx as u64 + 1) + i as u64),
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
        "phase5-reaudit-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "phase5-reaudit-fixes-v1".into(),
        "phase5-reaudit-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let pools: Vec<FloatingMana> = mana
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        pools,
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(9500),
        context,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
}

fn advance(game: GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("advance failed for {actor:?}: {e:?}"))
    .into_state()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|cand| cand.into_state())
}

fn mana_payment(entries: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: entries
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn oid(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(card)
        .unwrap_or_else(|| panic!("missing current identity for {card:?}"))
}

fn obj(game: &GameState, card: CardId) -> &GameObject {
    let id = oid(game, card);
    game.execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("missing object for {card:?}"))
}

fn pass_until_idle_or_pending(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if game.pending_decision().is_some() {
            break;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

fn advance_to_step(mut game: GameState, target_step: Step) -> GameState {
    for _ in 0..80 {
        if game.turn().expect("turn").position().step == target_step {
            return game;
        }
        if game.pending_decision().is_some() {
            return game;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn gray_merchant_of_asphodel_drains_devotion_and_gains_total_life_lost() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let gary = compile_card(
            &vocab,
            "Gray Merchant of Asphodel",
            "Creature \u{2014} Zombie",
            Some("{3}{B}{B}"),
            Some(("2", "4")),
            "When this creature enters, each opponent loses X life, where X is your devotion to black. You gain life equal to the life lost this way.",
        );
        let ench = compile_card(
            &vocab,
            "Black Pillar",
            "Enchantment",
            Some("{B}{B}{B}"),
            None,
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB, CAROL],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: gary,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: ench,
                },
            ],
            &[(ALICE, ManaType::Black, 5)],
        );

        let gary_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: gary_id,
                payment: Some(mana_payment(&[(ManaType::Black, 5)])),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert!(game.pending_decision().is_none());

        // Devotion to black = 3 (Black Pillar) + 2 (Gray Merchant) = 5.
        // Bob and Carol each lose 5 (10 total); Alice gains 10 (20 -> 30).
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(15))
        );
        assert_eq!(
            game.execution().life_total(CAROL),
            Some(&RulesInteger::from(15))
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(30))
        );
    });
}

#[test]
fn harsh_mercy_prompts_each_player_and_spares_all_chosen_creature_types() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let elf_type = vocab.resolve_label("Elf").expect("Elf");
        let goblin_type = vocab.resolve_label("Goblin").expect("Goblin");

        let mercy = compile_card(
            &vocab,
            "Harsh Mercy",
            "Sorcery",
            Some("{2}{W}"),
            None,
            "Each player chooses a creature type. Destroy all creatures that aren't of a type chosen this way. They can't be regenerated.",
        );
        let elf = compile_card(
            &vocab,
            "Llanowar Elf",
            "Creature \u{2014} Elf",
            Some("{G}"),
            Some(("1", "1")),
            "",
        );
        let goblin = compile_card(
            &vocab,
            "Raging Goblin",
            "Creature \u{2014} Goblin",
            Some("{R}"),
            Some(("1", "1")),
            "",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mercy,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: elf,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: goblin,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::White, 3)],
        );

        let mercy_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: mercy_id,
                payment: Some(mana_payment(&[(ManaType::White, 3)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let d1 = game.pending_decision().expect("Alice creature type prompt");
        assert_eq!(d1.chooser(), ALICE);
        let d1_id = d1.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: d1_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(elf_type)),
            },
        );

        let d2 = game.pending_decision().expect("Bob creature type prompt");
        assert_eq!(d2.chooser(), BOB);
        let d2_id = d2.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: d2_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(goblin_type)),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(4)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn patriarchs_bidding_returns_creatures_of_all_chosen_types() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let elf_type = vocab.resolve_label("Elf").expect("Elf");
        let goblin_type = vocab.resolve_label("Goblin").expect("Goblin");

        let bidding = compile_card(
            &vocab,
            "Patriarch's Bidding",
            "Sorcery",
            Some("{3}{B}{B}"),
            None,
            "Each player chooses a creature type. Each player returns all creature cards of a type chosen this way from their graveyard to the battlefield.",
        );
        let elf = compile_card(
            &vocab,
            "Llanowar Elf",
            "Creature \u{2014} Elf",
            Some("{G}"),
            Some(("1", "1")),
            "",
        );
        let goblin = compile_card(
            &vocab,
            "Raging Goblin",
            "Creature \u{2014} Goblin",
            Some("{R}"),
            Some(("1", "1")),
            "",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bidding,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: goblin,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: elf,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Black, 5)],
        );

        let bidding_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: bidding_id,
                payment: Some(mana_payment(&[(ManaType::Black, 5)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let d1 = game.pending_decision().expect("Alice prompt");
        let d1_id = d1.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: d1_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(elf_type)),
            },
        );

        let d2 = game.pending_decision().expect("Bob prompt");
        let d2_id = d2.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: d2_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(goblin_type)),
            },
        );
        game = pass_until_idle_or_pending(game);

        // Both Alice's Goblin (Bob's choice) and Bob's Elf (Alice's choice) return; Bear stays in GY.
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(4)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn grave_sifter_each_player_returns_only_their_own_chosen_type() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let elf_type = vocab.resolve_label("Elf").expect("Elf");
        let goblin_type = vocab.resolve_label("Goblin").expect("Goblin");

        let sifter = compile_card(
            &vocab,
            "Grave Sifter",
            "Creature \u{2014} Elemental Beast",
            Some("{5}{G}"),
            Some(("5", "7")),
            "When this creature enters, each player chooses a creature type and returns any number of cards of that type from their graveyard to their hand.",
        );
        let elf = compile_card(
            &vocab,
            "Llanowar Elf",
            "Creature \u{2014} Elf",
            Some("{G}"),
            Some(("1", "1")),
            "",
        );
        let goblin = compile_card(
            &vocab,
            "Raging Goblin",
            "Creature \u{2014} Goblin",
            Some("{R}"),
            Some(("1", "1")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: sifter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: elf.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: elf,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: goblin,
                },
            ],
            &[(ALICE, ManaType::Green, 6)],
        );

        let sifter_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: sifter_id,
                payment: Some(mana_payment(&[(ManaType::Green, 6)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        // Alice chooses Elf.
        let d1 = game.pending_decision().expect("Alice type prompt");
        let d1_id = d1.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: d1_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(elf_type)),
            },
        );

        // Alice returns her Elf.
        let d2 = game.pending_decision().expect("Alice GY select");
        let d2_id = d2.id();
        let RuleFrame::PromptChoice(pf2) = d2.frame() else {
            panic!("expected PromptChoice");
        };
        let ResolvedPromptDomain::Objects { candidates, .. } = &pf2.domain else {
            panic!("expected Objects prompt");
        };
        assert_eq!(candidates.len(), 1);
        let alice_pick = candidates.clone();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: d2_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(alice_pick)),
            },
        );

        // Bob chooses Goblin.
        let d3 = game.pending_decision().expect("Bob type prompt");
        let d3_id = d3.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: d3_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(goblin_type)),
            },
        );

        // Bob's candidates MUST ONLY contain his Goblin (NOT his Elf, even though Alice chose Elf!).
        let d4 = game.pending_decision().expect("Bob GY select");
        let d4_id = d4.id();
        let RuleFrame::PromptChoice(pf4) = d4.frame() else {
            panic!("expected PromptChoice");
        };
        let ResolvedPromptDomain::Objects { candidates, .. } = &pf4.domain else {
            panic!("expected Objects prompt");
        };
        let bob_goblin = oid(&game, CardId(4));
        assert_eq!(candidates, &vec![bob_goblin]);
        let bob_pick = candidates.clone();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: d4_id,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(bob_pick)),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Hand(ALICE));
        assert_eq!(obj(&game, CardId(4)).zone(), ObjectZone::Hand(BOB));
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn trigger_happy_noops_on_vanilla_target_and_triggers_chosen_ability() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let th = compile_card(
            &vocab,
            "Trigger Happy",
            "Instant",
            Some("{1}{R}"),
            None,
            "Choose a triggered ability of target permanent. It triggers. You control that ability.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let healer = compile_card(
            &vocab,
            "Soul Healer",
            "Creature \u{2014} Human",
            Some("{1}{W}"),
            Some(("1", "1")),
            "When this creature enters, you gain 3 life.",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: th.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: th,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: healer,
                },
            ],
            &[(ALICE, ManaType::Red, 4)],
        );

        // 1. Target vanilla Bear (0 triggered abilities) -> clean CR 608.2b no-op.
        let th1 = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(3));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: th1,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Red, 2)]),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(20))
        );

        // 2. Target Bob's Soul Healer (1 triggered ability) -> triggers under Alice's control!
        let th2 = oid(&game, CardId(2));
        let healer_id = oid(&game, CardId(4));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: th2,
                target: TargetRef::Object(healer_id),
                payment: mana_payment(&[(ManaType::Red, 2)]),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(23))
        );
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(20))
        );
    });
}

#[test]
fn staff_of_the_letter_magus_prompts_consonant_as_enters_and_gains_life() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let staff = compile_card(
            &vocab,
            "Staff of the Letter Magus",
            "Artifact",
            Some("{3}"),
            None,
            "As this artifact enters, choose a consonant other than N, R, S, or T.\nWhenever a player casts a spell, you gain 1 life for each time the chosen letter appears in that spell's name.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: staff,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Green, 5)],
        );

        let staff_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: staff_id,
                payment: Some(mana_payment(&[(ManaType::Green, 3)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let d = game.pending_decision().expect("consonant prompt");
        let did = d.id();
        let RuleFrame::PromptChoice(pf) = d.frame() else {
            panic!("expected PromptChoice, got {:?}", d.frame());
        };
        let ResolvedPromptDomain::Options { labels, .. } = &pf.domain else {
            panic!(
                "expected Options domain for letter choice, got {:?}",
                pf.domain
            );
        };
        // Pick "Z" (appears twice in "Grizzly Bears").
        let z_idx = labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case("Z"))
            .expect("Z in consonant labels");
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![
                    u8::try_from(z_idx).expect("u8"),
                ])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: bear_id,
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(22))
        );
    });
}

#[test]
fn nameless_race_caps_life_payment_and_sets_power_toughness() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let race = compile_card(
            &vocab,
            "Nameless Race",
            "Creature",
            Some("{3}{B}"),
            Some(("*", "*")),
            "Trample\nAs this creature enters, pay any amount of life. The amount you pay can't be more than the total number of white nontoken permanents your opponents control plus the total number of white cards in their graveyards.\nNameless Race's power and toughness are each equal to the life paid as it entered.",
        );
        let white_perm = compile_card(
            &vocab,
            "Savannah Lions",
            "Creature \u{2014} Bear",
            Some("{W}"),
            Some(("2", "1")),
            "",
        );
        let white_gy = compile_card(
            &vocab,
            "Healing Salve",
            "Instant",
            Some("{W}"),
            None,
            "You gain 3 life.",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: race,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: white_perm,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: white_gy.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: white_gy,
                },
            ],
            &[(ALICE, ManaType::Black, 4)],
        );

        let race_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: race_id,
                payment: Some(mana_payment(&[(ManaType::Black, 4)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let d = game.pending_decision().expect("life payment prompt");
        let did = d.id();
        let RuleFrame::PromptChoice(pf) = d.frame() else {
            panic!("expected PromptChoice, got {:?}", d.frame());
        };
        assert_eq!(
            pf.domain,
            ResolvedPromptDomain::Number {
                min: RulesInteger::from(0),
                max: RulesInteger::from(3),
            }
        );
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Number(RulesInteger::from(
                    3,
                ))),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(17))
        );
        let race_bf = oid(&game, CardId(1));
        let ev = game.execution().evaluated_characteristics().expect("eval");
        let pt = ev
            .get(race_bf)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("Nameless Race P/T");
        assert_eq!(pt.derived.power, RulesInteger::from(3));
        assert_eq!(pt.derived.toughness, RulesInteger::from(3));
    });
}

#[test]
fn mdfc_bolt_land_garden_of_freyalise_deducts_3_life_and_enters_untapped() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let mdfc = compile_two_face(
            &vocab,
            "Disciple of Freyalise // Garden of Freyalise",
            "modal_dfc",
            (
                "Disciple of Freyalise",
                "Creature \u{2014} Elf Druid",
                Some("{3}{G}{G}{G}"),
                Some(("3", "3")),
                "When this creature enters, you may sacrifice another creature. If you do, you gain X life and draw X cards, where X is that creature's power.",
            ),
            (
                "Garden of Freyalise",
                "Land",
                None,
                None,
                "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {G}.",
            ),
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mdfc,
            }],
            &[],
        );

        let land_id = oid(&game, CardId(1));
        game = advance(game, ALICE, GameCommand::PlayLand { land: land_id });

        let d = game.pending_decision().expect("pay 3 life prompt");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        assert!(game.pending_decision().is_none());
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(17))
        );
        assert_eq!(obj(&game, CardId(1)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(1)).tapped(), Some(false));
    });
}

#[test]
fn lively_dirge_enforces_total_mana_value_4_cap() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let dirge = compile_card(
            &vocab,
            "Lively Dirge",
            "Sorcery",
            Some("{1}{B}"),
            None,
            "Spree (Choose one or more additional costs.)\n+ {1} \u{2014} Search your library for a card, put it into your graveyard, then shuffle.\n+ {2} \u{2014} Return up to two creature cards with total mana value 4 or less from your graveyard to the battlefield.",
        );
        let mv3a = compile_card(
            &vocab,
            "Centaur Courser",
            "Creature \u{2014} Bear",
            Some("{2}{G}"),
            Some(("3", "3")),
            "",
        );
        let mv3b = compile_card(
            &vocab,
            "Hill Giant Jr",
            "Creature \u{2014} Bear",
            Some("{2}{R}"),
            Some(("3", "3")),
            "",
        );
        let mv2a = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mv2b = compile_card(
            &vocab,
            "Runeclaw Bear",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: dirge,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: mv3a,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: mv3b,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: mv2a,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: mv2b,
                },
            ],
            &[(ALICE, ManaType::Black, 4)],
        );

        let dirge_id = oid(&game, CardId(1));
        let mv3a_id = oid(&game, CardId(2));
        let mv3b_id = oid(&game, CardId(3));
        let mv2a_id = oid(&game, CardId(4));
        let mv2b_id = oid(&game, CardId(5));

        let pay = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Black, 4)])),
            modes: vec![CastMode {
                mode: 1,
                target: None,
                targets: vec![],
            }],
            ..CastingPayment::default()
        };
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: dirge_id,
                target: None,
                payment: pay,
            },
        );
        game = pass_until_idle_or_pending(game);

        let d = game.pending_decision().expect("GY return prompt");
        let did = d.id();
        // Selecting two MV-3 creatures (sum 6 > 4) MUST be rejected!
        let err = try_advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                    mv3a_id, mv3b_id,
                ])),
            },
        )
        .expect_err("total MV 6 must be rejected");
        assert!(matches!(
            err,
            GameError::Effect(EffectError::SelectionOutsideDomain)
        ));

        // Selecting two MV-2 creatures (sum 4 <= 4) MUST succeed!
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                    mv2a_id, mv2b_id,
                ])),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(obj(&game, CardId(4)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(5)).zone(), ObjectZone::Battlefield);
    });
}

#[test]
fn black_cat_cunning_thief_grants_play_permission_to_exiled_cards() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cat = compile_card(
            &vocab,
            "Black Cat, Cunning Thief",
            "Legendary Creature \u{2014} Human Rogue Villain",
            Some("{3}{B}{B}"),
            Some(("2", "3")),
            "When Black Cat enters, look at the top nine cards of target opponent's library, exile two of them face down, then put the rest on the bottom of their library in a random order. You may play the exiled cards for as long as they remain exiled. Mana of any type can be spent to cast spells this way.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut seeds = vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: cat,
        }];
        for i in 0..9u64 {
            seeds.push(SeedCard {
                card: CardId(10 + i),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            });
        }
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            seeds,
            &[(ALICE, ManaType::Black, 7)],
        );

        let cat_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: cat_id,
                payment: Some(mana_payment(&[(ManaType::Black, 5)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        if let Some(d) = game.pending_decision()
            && matches!(d.frame(), RuleFrame::TriggerTarget(_))
        {
            let did = d.id();
            game = advance(
                game,
                ALICE,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::TriggerTarget(TargetRef::Player(BOB)),
                },
            );
            game = pass_until_idle_or_pending(game);
        }

        let d = game.pending_decision().expect("exile 2 prompt");
        let did = d.id();
        let RuleFrame::PromptChoice(pf) = d.frame() else {
            panic!("expected PromptChoice, got {:?}", d.frame());
        };
        let ResolvedPromptDomain::Objects { candidates, .. } = &pf.domain else {
            panic!("expected Objects prompt");
        };
        assert_eq!(candidates.len(), 9);
        let chosen = vec![candidates[0], candidates[1]];
        let first_exiled_card_id = game
            .execution()
            .window()
            .cards()
            .get(chosen[0])
            .and_then(GameObject::card_id)
            .expect("card id");
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(chosen)),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(obj(&game, first_exiled_card_id).zone(), ObjectZone::Exile);
        let exiled_oid = oid(&game, first_exiled_card_id);
        // Alice casts the exiled Bear using Black mana ("Mana of any type can be spent to cast spells this way")!
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: exiled_oid,
                payment: Some(mana_payment(&[(ManaType::Black, 2)])),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(
            obj(&game, first_exiled_card_id).zone(),
            ObjectZone::Battlefield
        );
    });
}

#[test]
fn ulamog_the_ceaseless_hunger_exiles_defending_players_top_20_cards() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ulamog = compile_card(
            &vocab,
            "Ulamog, the Ceaseless Hunger",
            "Legendary Creature \u{2014} Eldrazi",
            Some("{10}"),
            Some(("10", "10")),
            "When you cast this spell, exile two target permanents.\nIndestructible\nWhenever Ulamog attacks, defending player exiles the top twenty cards of their library.",
        );
        let filler = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut seeds = vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: ulamog,
        }];
        for i in 0..20u64 {
            seeds.push(SeedCard {
                card: CardId(100 + i),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(200 + i),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            });
        }
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::DeclareAttackers,
            20,
            seeds,
            &[],
        );
        let alice_lib_before = game.execution().window().cards().library(ALICE).len();
        let bob_lib_before = game.execution().window().cards().library(BOB).len();

        let ulamog_id = oid(&game, CardId(1));
        let d = game.pending_decision().expect("declare attackers");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: ulamog_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(
            game.execution().window().cards().library(ALICE).len(),
            alice_lib_before
        );
        assert_eq!(
            game.execution().window().cards().library(BOB).len(),
            bob_lib_before - 20
        );
    });
}

#[test]
fn stitchers_graft_sacrifices_previously_equipped_creature_when_unattached() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let graft = compile_card(
            &vocab,
            "Stitcher's Graft",
            "Artifact \u{2014} Equipment",
            Some("{1}"),
            None,
            "Equipped creature gets +3/+3.\nWhenever equipped creature attacks, it doesn't untap during its controller's next untap step.\nWhenever this Equipment becomes unattached from a permanent, sacrifice that permanent.\nEquip {2}",
        );
        let bear_a = compile_card(
            &vocab,
            "Bear Alpha",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let bear_b = compile_card(
            &vocab,
            "Bear Beta",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: graft,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear_a,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear_b,
                },
            ],
            &[(ALICE, ManaType::Colourless, 4)],
        );

        let graft_id = oid(&game, CardId(1));
        let bear_a_id = oid(&game, CardId(2));
        let bear_b_id = oid(&game, CardId(3));
        let equip_ab = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(graft_id)
            .expect("graft")
            .printed_text
            .activated[0]
            .id;

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: graft_id,
                ability: equip_ab,
                target: TargetRef::Object(bear_a_id),
                payment: Some(mana_payment(&[(ManaType::Colourless, 2)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        // Move Stitcher's Graft to Bear Beta -> Bear Alpha becomes unattached and must be sacrificed!
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: graft_id,
                ability: equip_ab,
                target: TargetRef::Object(bear_b_id),
                payment: Some(mana_payment(&[(ManaType::Colourless, 2)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Graveyard(ALICE));
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(1)).zone(), ObjectZone::Battlefield);
    });
}

#[test]
fn painbringer_gives_minus_x_minus_x_equal_to_cards_exiled_as_cost() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let pb = compile_card(
            &vocab,
            "Painbringer",
            "Creature \u{2014} Human Minion",
            Some("{2}{B}{B}"),
            Some(("1", "1")),
            "{T}, Exile any number of cards from your graveyard: Target creature gets -X/-X until end of turn, where X is the number of cards exiled this way.",
        );
        let giant = compile_card(
            &vocab,
            "Hill Giant",
            "Creature \u{2014} Bear",
            Some("{3}{R}"),
            Some(("3", "3")),
            "",
        );
        let gy_card = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: pb,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: giant,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: gy_card.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: gy_card,
                },
            ],
            &[],
        );

        let pb_id = oid(&game, CardId(1));
        let giant_id = oid(&game, CardId(2));
        let gy1 = oid(&game, CardId(3));
        let gy2 = oid(&game, CardId(4));
        let ab_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(pb_id)
            .expect("pb")
            .printed_text
            .activated[0]
            .id;

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateWithCostObjects {
                source: pb_id,
                ability: ab_id,
                granting_effect: None,
                target: Some(TargetRef::Object(giant_id)),
                objects: vec![gy1, gy2],
                payment: None,
            },
        );
        game = pass_until_idle_or_pending(game);

        let ev = game.execution().evaluated_characteristics().expect("eval");
        let pt = ev
            .get(giant_id)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("Hill Giant P/T");
        assert_eq!(pt.derived.power, RulesInteger::from(1));
        assert_eq!(pt.derived.toughness, RulesInteger::from(1));
    });
}

#[test]
fn lotus_vale_interactive_as_enters_sacrifice_or_graveyard() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let vale = compile_card(
            &vocab,
            "Lotus Vale",
            "Land",
            None,
            None,
            "If this land would enter, sacrifice two untapped lands instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add three mana of any one color.",
        );
        let forest = compile_card(
            &vocab,
            "Forest",
            "Basic Land \u{2014} Forest",
            None,
            None,
            "{T}: Add {G}.",
        );

        // Case A: Only 1 untapped land -> cannot sacrifice 2 -> 0 sacrificed, Lotus Vale goes to graveyard.
        let mut game_a = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: vale.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: forest.clone(),
                },
            ],
            &[],
        );
        let vale_a = oid(&game_a, CardId(1));
        game_a = advance(game_a, ALICE, GameCommand::PlayLand { land: vale_a });
        assert_eq!(obj(&game_a, CardId(1)).zone(), ObjectZone::Graveyard(ALICE));
        assert_eq!(obj(&game_a, CardId(2)).zone(), ObjectZone::Battlefield);

        // Case B: 3 untapped lands -> interactive PromptChoice to choose which 2 lands to sacrifice!
        let mut game_b = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: vale,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: forest.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: forest.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: forest,
                },
            ],
            &[],
        );
        let vale_b = oid(&game_b, CardId(1));
        game_b = advance(game_b, ALICE, GameCommand::PlayLand { land: vale_b });

        let d = game_b
            .pending_decision()
            .expect("interactive sacrifice-2-lands prompt");
        let did = d.id();
        let RuleFrame::PromptChoice(pf) = d.frame() else {
            panic!("expected PromptChoice, got {:?}", d.frame());
        };
        let ResolvedPromptDomain::Objects {
            candidates,
            min,
            max,
            ..
        } = &pf.domain
        else {
            panic!("expected Objects prompt, got {:?}", pf.domain);
        };
        assert_eq!(candidates.len(), 3);
        assert_eq!(*min, 2);
        assert_eq!(*max, 2);
        let pick = vec![candidates[0], candidates[1]];
        game_b = advance(
            game_b,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(pick)),
            },
        );
        assert_eq!(obj(&game_b, CardId(1)).zone(), ObjectZone::Battlefield);
        let bf_forests = [CardId(2), CardId(3), CardId(4)]
            .into_iter()
            .filter(|&c| obj(&game_b, c).zone() == ObjectZone::Battlefield)
            .count();
        assert_eq!(bf_forests, 1);
    });
}

#[test]
fn malicious_malfunction_exiles_creature_entering_later_same_turn() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let mm = compile_card(
            &vocab,
            "Malicious Malfunction",
            "Sorcery",
            Some("{1}{B}{B}"),
            None,
            "All creatures get -2/-2 until end of turn. If a creature would die this turn, exile it instead.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mm,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            &[
                (ALICE, ManaType::Black, 3),
                (ALICE, ManaType::Green, 2),
                (ALICE, ManaType::Red, 1),
            ],
        );

        let mm_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: mm_id,
                payment: Some(mana_payment(&[(ManaType::Black, 3)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: bear_id,
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let bear_bf = oid(&game, CardId(2));
        let bolt_id = oid(&game, CardId(3));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Object(bear_bf),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = pass_until_idle_or_pending(game);

        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Exile);
    });
}

#[test]
fn destructive_tampering_blocks_creature_entering_later_same_turn() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let dt = compile_card(
            &vocab,
            "Destructive Tampering",
            "Sorcery",
            Some("{2}{R}"),
            None,
            "Choose one \u{2014}\n\u{2022} Destroy target artifact.\n\u{2022} Creatures without flying can't block this turn.",
        );
        let attacker = compile_card(
            &vocab,
            "Hill Giant",
            "Creature \u{2014} Bear",
            Some("{3}{R}"),
            Some(("3", "3")),
            "",
        );
        let blocker = compile_card(
            &vocab,
            "Ambush Bear",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "Flash",
        );

        let flyer = compile_card(
            &vocab,
            "Storm Crow",
            "Creature \u{2014} Bird",
            Some("{1}{U}"),
            Some(("1", "2")),
            "Flying",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: dt,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: attacker,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: blocker,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: flyer,
                },
            ],
            &[(ALICE, ManaType::Red, 3), (BOB, ManaType::Green, 2)],
        );

        let dt_id = oid(&game, CardId(1));
        let pay = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Red, 3)])),
            modes: vec![CastMode {
                mode: 1,
                target: None,
                targets: vec![],
            }],
            ..CastingPayment::default()
        };
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: dt_id,
                target: None,
                payment: pay,
            },
        );
        game = pass_until_idle_or_pending(game);

        // Pass priority to Bob; Bob flashes in Ambush Bear AFTER Destructive Tampering resolved!
        game = advance(game, ALICE, GameCommand::Pass);
        let blocker_hand = oid(&game, CardId(3));
        game = advance(
            game,
            BOB,
            GameCommand::CastUntargeted {
                spell: blocker_hand,
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        game = advance_to_step(game, Step::DeclareAttackers);
        let atk_id = oid(&game, CardId(2));
        let blk_id = oid(&game, CardId(3));
        let d_atk = game.pending_decision().expect("attack decision");
        let d_atk_id = d_atk.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: d_atk_id,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = advance_to_step(game, Step::DeclareBlockers);

        let d_blk = game.pending_decision().expect("block decision");
        let d_blk_id = d_blk.id();
        let err = try_advance(
            &game,
            BOB,
            GameCommand::Reply {
                decision: d_blk_id,
                choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: blk_id,
                    attacker: atk_id,
                }]),
            },
        )
        .expect_err("non-flying creature entering later must NOT be allowed to block");
        assert!(matches!(err, GameError::Effect(_)));
    });
}

#[test]
fn shielding_plax_on_opponents_creature_protects_from_opponent_not_aura_controller() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let plax = compile_card(
            &vocab,
            "Shielding Plax",
            "Enchantment \u{2014} Aura",
            Some("{2}{G/U}"),
            None,
            "Enchant creature\nWhen this Aura enters, draw a card.\nEnchanted creature can't be the target of spells or abilities your opponents control.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: plax,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bolt.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            &[
                (ALICE, ManaType::Green, 3),
                (ALICE, ManaType::Red, 1),
                (BOB, ManaType::Red, 1),
            ],
        );

        let plax_id = oid(&game, CardId(1));
        let bob_bear = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: plax_id,
                target: TargetRef::Object(bob_bear),
                payment: mana_payment(&[(ManaType::Green, 3)]),
            },
        );
        game = pass_until_idle_or_pending(game);

        // Pass priority to Bob: Bob (Alice's opponent) MUST NOT be able to target his own Bear!
        game = advance(game, ALICE, GameCommand::Pass);
        let bob_bolt = oid(&game, CardId(3));
        let err = try_advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: bob_bolt,
                target: TargetRef::Object(bob_bear),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        )
        .expect_err("Bob is Alice's opponent and must NOT target Shielding Plax'd creature");
        assert!(matches!(err, GameError::Effect(EffectError::IllegalTarget)));

        // Bob casts Lightning Bolt at Alice instead so priority returns to Alice in the SAME step (keeping Alice's {R})!
        game = advance(
            game,
            BOB,
            GameCommand::CastPaid {
                spell: bob_bolt,
                target: TargetRef::Player(ALICE),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = advance(game, BOB, GameCommand::Pass);
        // Alice (Shielding Plax's controller) CAN target Bob's Bear in response!
        let alice_bolt = oid(&game, CardId(4));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: alice_bolt,
                target: TargetRef::Object(bob_bear),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn rejoin_the_fight_allows_opponents_to_choose_freshly_milled_creatures() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let rtf = compile_card(
            &vocab,
            "Rejoin the Fight",
            "Sorcery",
            Some("{5}{B}"),
            None,
            "Mill three cards. Then starting with the next opponent in turn order, each opponent chooses a creature card in your graveyard that hasn't been chosen. Return each card chosen this way to the battlefield under your control.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: rtf,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Black, 6)],
        );

        let rtf_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: rtf_id,
                payment: Some(mana_payment(&[(ManaType::Black, 6)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        let d = game
            .pending_decision()
            .expect("Bob chooses a freshly milled creature");
        let did = d.id();
        assert_eq!(d.chooser(), BOB);
        let RuleFrame::PromptChoice(pf) = d.frame() else {
            panic!("expected PromptChoice, got {:?}", d.frame());
        };
        let ResolvedPromptDomain::Objects { candidates, .. } = &pf.domain else {
            panic!("expected Objects prompt");
        };
        assert_eq!(candidates.len(), 3);
        let pick = vec![candidates[0]];
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(pick)),
            },
        );
        game = pass_until_idle_or_pending(game);

        let bf_bears = [CardId(2), CardId(3), CardId(4)]
            .into_iter()
            .filter(|&c| obj(&game, c).zone() == ObjectZone::Battlefield)
            .count();
        assert_eq!(bf_bears, 1);
    });
}
