//! Live `GameState` E2E regression suite for the 6 systemic semantic fixes across
//! `oracle_compiler`, `card_programs`, and `engine`:
//!
//! 1. Aura & Equipment `AttachedHost` scoping & LKI:
//!    - `Volition Reins` (ETB intervening-if untaps enchanted permanent, not self)
//!    - `Maze's Mantle` (ETB intervening-if grants hexproof to enchanted creature, not self)
//!    - `Solid Footing` (conditional static `As long as enchanted creature has vigilance, it ...`)
//!    - `Candletrap` (sacrificed Aura activation still resolves `AttachedHost` via LKI)
//!    - `One with the Kami` (`AnyOf` dies trigger fires when enchanted creature dies)
//! 2. Anaphora / `BindingId` isolation & attack-trigger `DefendingPlayer`:
//!    - `Spry and Mighty` (draw binding does not clobber chosen creatures for +X/+X and trample)
//!    - `Sparring Dummy` (optional land move does not clobber milled Lesson check)
//!    - `Ulamog, the Ceaseless Hunger` (attack trigger exiles defending player's library, not controller's)
//!    - `Zara, Renegade Recruiter` (multiplayer attack trigger puts stolen creature attacking defending player)
//! 3. LKI on dies / LTB & ETB `ChosenX` propagation:
//!    - `Cultivator of Blades` (attack trigger uses LKI power if killed before resolution)
//!    - `Walking Archive` (upkeep trigger uses LKI +1/+1 counters if destroyed before resolution)
//!    - `Rhovanion Rampager` (dies trigger amasses X equal to last-known power)
//!    - `Vrestin, Menoptra Leader` (ETB trigger reads spell `ChosenX` to create X Insect tokens)
//!    - `Zurgo Stormrender` (LTB trigger reads pre-departure attacking state via LKI)
//! 4. `and/or` multi-type card selection:
//!    - `Relentless Pursuit` (allows selecting both a creature card and a land card from revealed cards)
//! 5. Activated modal uniqueness (`OncePerTurn` / `OncePerGame`):
//!    - `Kargan Intimidator` (forbids repeating a mode in the same turn)
//!    - `Three Bowls of Porridge` (forbids repeating a mode across turns in the same game)
//! 6. MDFC bolt-land entry choice, CR 205.1b type retention, Layer 6 grant+remove ordering,
//!    and Un-set / Acorn Tabletop Honor System support:
//!    - `Witch Enchanter // Witch-Blessed Meadow` (PayLife(true) and PayLife(false) consume choice cleanly)
//!    - `Spike Tiller` (animating an Artifact Land retains Artifact and Land types per CR 205.1b)
//!    - `Sugar Coat` (Layer 6 removes prior abilities before granting Food ability)
//!    - `Goblin Cruciverbalist`, `Scavenger Hunt`, `Nocturno of Myra's Marvels` (Un-set/Acorn full support)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::{CardType, KeywordAbility},
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::{BasicLandType, EntryChoice},
    mana::{
        CastMode, CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType,
    },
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

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Alien",
        "Army",
        "Artificer",
        "Bear",
        "Coward",
        "Eldrazi",
        "Elf",
        "Goblin",
        "Golem",
        "Guest",
        "Human",
        "Insect",
        "Orc",
        "Performer",
        "Phyrexian",
        "Pirate",
        "Scarecrow",
        "Scout",
        "Servo",
        "Spike",
        "Spirit",
        "Vampire",
        "Warlock",
        "Warrior",
        "Wizard",
        "Wolf",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-fixes".into(), [41u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_card_with_flag(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
    required_by_base_formats: bool,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000041".to_string()),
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
        required_by_base_formats,
        program_evidence: "systemic-semantic-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    compile_card_with_flag(vocab, name, type_line, mana_cost, pt, oracle_text, true)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000042".to_string()),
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
        program_evidence: "systemic-semantic-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {full_name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {full_name}: {e:?}"));
    program
}

// Test fixture helper keeps game-seed parameters explicit at each call site.
#[allow(clippy::too_many_arguments)]
fn start_game_with_setup(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    setup: impl FnOnce(&mut GameState) -> Result<(), spellwake_engine::game::GameError>,
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..25 {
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
        "systemic-semantic-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "systemic-semantic-fixes-v1".into(),
        "systemic-semantic-fixes".into(),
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
        GameId(9400),
        context,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            setup(game)
        },
    )
    .expect("initialize game")
    .into_state()
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_setup(vocab, seats, active, step, life, cards, mana, |_| Ok(()))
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
) -> Result<GameState, spellwake_engine::game::GameError> {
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

fn holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => holder,
        other => panic!("expected priority ready, got {other:?}"),
    }
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(d) = game.pending_decision() {
            if let RuleFrame::TimestampOrder(order) = d.frame() {
                let did = d.id();
                let chooser = order.chooser();
                let members = order.members().iter().map(|m| m.member).collect();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::TimestampOrder(members),
                    },
                );
                continue;
            }
            break;
        }
        if game.execution().window().entries().is_empty()
            && game.execution().window().resolving().is_none()
        {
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

fn pass_until_decision_or_step(mut game: GameState, target_step: Step) -> GameState {
    for _ in 0..80 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.turn().expect("turn").position().step == target_step {
            return game;
        }
        let p = holder(&game);
        game = advance(game, p, GameCommand::Pass);
    }
    panic!(
        "failed to reach {target_step:?}; stuck at {:?}",
        game.turn().expect("turn").position().step
    );
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .expect("seat life")
}

// =========================================================================
// Cluster 1: Aura & Equipment AttachedHost scoping & LKI
// =========================================================================

#[test]
fn cluster1_volition_reins_untaps_enchanted_permanent_not_self() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let reins = compile_card(
            &vocab,
            "Volition Reins",
            "Enchantment \u{2014} Aura",
            Some("{3}{U}{U}{U}"),
            None,
            "Enchant permanent\nWhen this Aura enters, if enchanted permanent is tapped, untap it.\nYou control enchanted permanent.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mut game = start_game_with_setup(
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
                    program: reins,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Blue, 6)],
            |g| {
                let id = oid(g, CardId(2));
                g.seed_permanent_tapped(id, true)
            },
        );
        let spell_id = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        assert_eq!(obj(&game, CardId(2)).tapped(), Some(true));

        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: spell_id,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Blue, 6)]),
            },
        );
        game = resolve_stack(game);

        assert_eq!(
            obj(&game, CardId(2)).tapped(),
            Some(false),
            "Volition Reins ETB trigger must untap the enchanted permanent, not itself"
        );
        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval.get(oid(&game, CardId(2))).and_then(|c| c.controller),
            Some(ALICE),
            "Alice must control the enchanted permanent"
        );
    });
}

#[test]
fn cluster1_mazes_mantle_grants_hexproof_to_enchanted_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let mantle = compile_card(
            &vocab,
            "Maze's Mantle",
            "Enchantment \u{2014} Aura",
            Some("{2}{G}"),
            None,
            "Flash\nEnchant creature\nWhen this Aura enters, if enchanted creature has toxic, that creature gains hexproof until end of turn.\nEnchanted creature gets +2/+2.",
        );
        let toxic_creature = compile_card(
            &vocab,
            "Crawling Chorus",
            "Creature \u{2014} Phyrexian",
            Some("{W}"),
            Some(("1", "1")),
            "Toxic 1",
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
                    program: mantle,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: toxic_creature,
                },
            ],
            &[(ALICE, ManaType::Green, 3)],
        );
        let spell_id = oid(&game, CardId(1));
        let host_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: spell_id,
                target: TargetRef::Object(host_id),
                payment: mana_payment(&[(ManaType::Green, 3)]),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let host = eval.get(oid(&game, CardId(2))).expect("host eval");
        assert!(
            host.keywords.contains(&KeywordAbility::Hexproof),
            "Maze's Mantle ETB trigger must grant Hexproof to enchanted creature, got {:?}",
            host.keywords
        );
    });
}

#[test]
fn cluster1_solid_footing_assigns_damage_by_toughness_for_enchanted_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let footing = compile_card(
            &vocab,
            "Solid Footing",
            "Enchantment \u{2014} Aura",
            Some("{W}"),
            None,
            "Flash\nEnchant creature\nEnchanted creature gets +1/+1.\nAs long as enchanted creature has vigilance, it assigns combat damage equal to its toughness rather than its power.",
        );
        let wall_vigil = compile_card(
            &vocab,
            "Vigilant Guard",
            "Creature \u{2014} Human",
            Some("{2}{W}"),
            Some(("1", "5")),
            "Vigilance",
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
                    program: footing,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: wall_vigil,
                },
            ],
            &[(ALICE, ManaType::White, 1)],
        );
        let spell_id = oid(&game, CardId(1));
        let host_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: spell_id,
                target: TargetRef::Object(host_id),
                payment: mana_payment(&[(ManaType::White, 1)]),
            },
        );
        game = resolve_stack(game);

        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let attacker_id = oid(&game, CardId(2));
        let d = game.pending_decision().expect("declare attackers");
        assert!(matches!(
            d.frame(),
            RuleFrame::Combat(CombatDecision::Attackers(_))
        ));
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: attacker_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = pass_until_decision_or_step(game, Step::DeclareBlockers);
        if let Some(d) = game.pending_decision()
            && matches!(d.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
        {
            let did = d.id();
            game = advance(
                game,
                BOB,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::DeclareBlockers(Vec::new()),
                },
            );
        }
        game = pass_until_decision_or_step(game, Step::PostcombatMain);

        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(14),
            "Enchanted 1/5 Vigilance creature (+1/+1 -> 2/6) must deal 6 toughness damage, not 2 power"
        );
    });
}

#[test]
fn cluster1_candletrap_sacrificed_aura_exiles_attached_host_via_lki() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let candletrap = compile_card(
            &vocab,
            "Candletrap",
            "Enchantment \u{2014} Aura",
            Some("{W}"),
            None,
            "Enchant creature\nEnchanted creature has defender.\nPrevent all combat damage that would be dealt by enchanted creature.\nCoven \u{2014} {2}{W}, Sacrifice this Aura: Exile enchanted creature. Activate only if you control three or more creatures with different powers.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let c1 = compile_card(
            &vocab,
            "C1",
            "Creature \u{2014} Human",
            Some("{W}"),
            Some(("1", "1")),
            "",
        );
        let c2 = compile_card(
            &vocab,
            "C2",
            "Creature \u{2014} Human",
            Some("{1}{W}"),
            Some(("2", "2")),
            "",
        );
        let c3 = compile_card(
            &vocab,
            "C3",
            "Creature \u{2014} Human",
            Some("{2}{W}"),
            Some(("3", "3")),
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
                    program: candletrap,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: c1,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: c2,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: c3,
                },
            ],
            &[(ALICE, ManaType::White, 4)],
        );
        let spell_id = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: spell_id,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::White, 1)]),
            },
        );
        game = resolve_stack(game);

        let aura_id = oid(&game, CardId(1));
        let ability_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(aura_id)
            .expect("aura")
            .printed_text
            .activated[0]
            .id;
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: aura_id,
                ability: ability_id,
                payment: Some(mana_payment(&[(ManaType::White, 3)])),
            },
        );
        game = resolve_stack(game);

        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Exile,
            "Sacrificing Candletrap must exile the enchanted creature using AttachedHost LKI"
        );
    });
}

#[test]
fn cluster1_one_with_the_kami_triggers_when_enchanted_creature_dies() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let kami = compile_card(
            &vocab,
            "One with the Kami",
            "Enchantment \u{2014} Aura",
            Some("{3}{G}"),
            None,
            "Flash\nEnchant creature you control\nWhenever enchanted creature or another modified creature you control dies, create X 1/1 colorless Spirit creature tokens, where X is that creature's power. (Equipment, Auras you control, and counters are modifications.)",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("3", "3")),
            "",
        );
        let murder = compile_card(
            &vocab,
            "Murder",
            "Instant",
            Some("{1}{B}{B}"),
            None,
            "Destroy target creature.",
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
                    program: kami,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: murder,
                },
            ],
            &[(ALICE, ManaType::Green, 4), (ALICE, ManaType::Black, 3)],
        );
        let kami_spell = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: kami_spell,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Green, 4)]),
            },
        );
        game = resolve_stack(game);

        let murder_spell = oid(&game, CardId(3));
        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: murder_spell,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Black, 3)]),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let spirit_tokens = eval
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield
                    && o.controller == Some(ALICE)
                    && o.has_type(CardType::Creature)
                    && game
                        .execution()
                        .window()
                        .cards()
                        .get(o.object)
                        .is_some_and(|g| g.card_id().is_none())
            })
            .count();
        assert_eq!(
            spirit_tokens, 3,
            "Killing the enchanted 3/3 creature must trigger One with the Kami and create 3 Spirit tokens"
        );
    });
}

// =========================================================================
// Cluster 2: Anaphora / BindingId isolation & DefendingPlayer
// =========================================================================

#[test]
fn cluster2_spry_and_mighty_pumps_chosen_creatures_not_drawn_cards() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let spry = compile_card(
            &vocab,
            "Spry and Mighty",
            "Sorcery",
            Some("{4}{G}"),
            None,
            "Choose exactly two creatures you control. You draw X cards and the chosen creatures get +X/+X and gain trample until end of turn, where X is the difference between the chosen creatures' powers.",
        );
        let small = compile_card(
            &vocab,
            "Small Bear",
            "Creature \u{2014} Bear",
            Some("{G}"),
            Some(("1", "1")),
            "",
        );
        let big = compile_card(
            &vocab,
            "Big Bear",
            "Creature \u{2014} Bear",
            Some("{3}{G}"),
            Some(("5", "5")),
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
                    program: spry,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: small,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: big,
                },
            ],
            &[(ALICE, ManaType::Green, 5)],
        );
        let hand_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        let spry_spell = oid(&game, CardId(1));
        let small_id = oid(&game, CardId(2));
        let big_id = oid(&game, CardId(3));

        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spry_spell,
                payment: Some(mana_payment(&[(ManaType::Green, 5)])),
            },
        );
        game = resolve_stack(game);

        if let Some(d) = game.pending_decision()
            && let RuleFrame::PromptChoice(frame) = d.frame()
        {
            let did = d.id();
            let chooser = frame.chooser;
            game = advance(
                game,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                        small_id, big_id,
                    ])),
                },
            );
        }
        game = resolve_stack(game);

        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after,
            hand_before - 1 + 4,
            "Spry and Mighty must draw X = 5 - 1 = 4 cards"
        );

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let s = eval.get(small_id).expect("small");
        let b = eval.get(big_id).expect("big");
        assert_eq!(
            s.power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone()),
            Some(RulesInteger::from(5)),
            "Chosen 1/1 must get +4/+4 -> 5/5"
        );
        assert_eq!(
            b.power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone()),
            Some(RulesInteger::from(9)),
            "Chosen 5/5 must get +4/+4 -> 9/9"
        );
        assert!(s.keywords.contains(&KeywordAbility::Trample));
        assert!(b.keywords.contains(&KeywordAbility::Trample));
    });
}

#[test]
fn cluster2_sparring_dummy_milled_lesson_gains_life() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let dummy = compile_card(
            &vocab,
            "Sparring Dummy",
            "Artifact Creature \u{2014} Scarecrow",
            Some("{1}{G}"),
            Some(("1", "3")),
            "Defender\n{T}: Mill a card. You may put a land card milled this way into your hand. You gain 2 life if a Lesson card is milled this way. (To mill a card, put the top card of your library into your graveyard.)",
        );
        let lesson = compile_card(
            &vocab,
            "Test Lesson",
            "Sorcery \u{2014} Lesson",
            Some("{1}"),
            None,
            "You gain 1 life.",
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
                    program: dummy,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: lesson,
                },
            ],
            &[],
        );
        let dummy_id = oid(&game, CardId(1));
        let ability_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(dummy_id)
            .expect("dummy")
            .printed_text
            .activated[0]
            .id;
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: dummy_id,
                ability: ability_id,
                payment: None,
            },
        );
        game = resolve_stack(game);
        while let Some(d) = game.pending_decision() {
            let did = d.id();
            match d.frame() {
                RuleFrame::OptionalEffect(opt) => {
                    let chooser = opt.chooser();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                }
                RuleFrame::PromptChoice(pc) => {
                    let chooser = pc.chooser;
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                                Vec::new(),
                            )),
                        },
                    );
                }
                other => panic!("unexpected frame: {other:?}"),
            }
            game = resolve_stack(game);
        }

        assert_eq!(
            life_of(&game, ALICE),
            RulesInteger::from(22),
            "Milling a Lesson card with Sparring Dummy must gain 2 life even when no land is put into hand"
        );
    });
}

#[test]
fn cluster2_ulamog_exiles_defending_player_library_not_controllers() {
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
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ulamog,
            }],
            &[],
        );
        let alice_lib_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Library(ALICE))
            .count();
        let bob_lib_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Library(BOB))
            .count();

        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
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
        game = resolve_stack(game);

        let alice_lib_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Library(ALICE))
            .count();
        let bob_lib_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Library(BOB))
            .count();

        assert_eq!(
            alice_lib_after, alice_lib_before,
            "Attacking with Ulamog must NOT exile Alice's own library"
        );
        assert_eq!(
            bob_lib_after,
            bob_lib_before - 20,
            "Attacking Bob with Ulamog must exile the top 20 cards of Bob's library"
        );
    });
}

#[test]
fn cluster2_zara_multiplayer_stolen_creature_attacks_defending_player() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let zara = compile_card(
            &vocab,
            "Zara, Renegade Recruiter",
            "Legendary Creature \u{2014} Human Pirate",
            Some("{3}{U}{R}"),
            Some(("4", "3")),
            "Flying\nWhenever Zara attacks, look at defending player's hand. You may put a creature card from it onto the battlefield under your control tapped and attacking that player or a planeswalker they control. Return that creature to its owner's hand at the beginning of the next end step.",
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
            vec![ALICE, BOB, CAROL],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: zara,
                },
                SeedCard {
                    card: CardId(2),
                    owner: CAROL,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
            ],
            &[],
        );

        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let zara_id = oid(&game, CardId(1));
        let d = game.pending_decision().expect("declare attackers");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: zara_id,
                    defender: CAROL,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = resolve_stack(game);
        while let Some(d) = game.pending_decision() {
            let did = d.id();
            match d.frame() {
                RuleFrame::OptionalEffect(opt) => {
                    let chooser = opt.chooser();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                        },
                    );
                }
                RuleFrame::PromptChoice(pc) => {
                    let chooser = pc.chooser;
                    let bear_id = oid(&game, CardId(2));
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                                bear_id,
                            ])),
                        },
                    );
                }
                RuleFrame::TokenDefender(_) => {
                    game = advance(
                        game,
                        ALICE,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::TokenDefender(TargetRef::Player(CAROL)),
                        },
                    );
                }
                other => panic!("unexpected frame: {other:?}"),
            }
            game = resolve_stack(game);
        }

        game = pass_until_decision_or_step(game, Step::DeclareBlockers);
        while let Some(d) = game.pending_decision() {
            if let RuleFrame::Combat(CombatDecision::Blockers(b)) = d.frame() {
                let did = d.id();
                let defender = b.defending_player();
                game = advance(
                    game,
                    defender,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::DeclareBlockers(Vec::new()),
                    },
                );
            } else {
                break;
            }
        }
        game = pass_until_decision_or_step(game, Step::PostcombatMain);

        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(20),
            "Bob was not attacked and must remain at 20 life"
        );
        assert_eq!(
            life_of(&game, CAROL),
            RulesInteger::from(14),
            "Carol must take 4 (Zara) + 2 (stolen Bear) = 6 damage -> 14 life"
        );
    });
}

// =========================================================================
// Cluster 3: LKI on dies / LTB & ETB ChosenX propagation
// =========================================================================

#[test]
fn cluster3_cultivator_of_blades_attack_trigger_uses_lki_power_after_killed() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cultivator = compile_card(
            &vocab,
            "Cultivator of Blades",
            "Creature \u{2014} Elf Artificer",
            Some("{3}{G}{G}"),
            Some(("3", "3")),
            "Fabricate 2 (When this creature enters, put two +1/+1 counters on it or create two 1/1 colorless Servo artifact creature tokens.)\nWhenever this creature attacks, you may have other attacking creatures get +X/+X until end of turn, where X is this creature's power.",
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
        let mountain = compile_card(
            &vocab,
            "Mountain",
            "Basic Land \u{2014} Mountain",
            None,
            None,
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
                    program: cultivator,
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
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: mountain,
                },
            ],
            &[],
        );

        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let cult_id = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        let d = game.pending_decision().expect("declare attackers");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: cult_id,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: bear_id,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        // Alice passes priority with attack trigger on stack; Bob taps Mountain and bolts Cultivator.
        game = advance(game, ALICE, GameCommand::Pass);
        let mtn_id = oid(&game, CardId(4));
        game = advance(
            game,
            BOB,
            GameCommand::ActivateMana {
                source: mtn_id,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
            },
        );
        let bolt_id = oid(&game, CardId(3));
        game = advance(
            game,
            BOB,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Object(cult_id),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_stack(game);
        if let Some(d) = game.pending_decision()
            && let RuleFrame::OptionalEffect(opt) = d.frame()
        {
            let did = d.id();
            let chooser = opt.chooser();
            game = advance(
                game,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                },
            );
        }
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval.get(bear_id)
                .and_then(|c| c.power_toughness.as_ref())
                .map(|pt| pt.derived.power.clone()),
            Some(RulesInteger::from(5)),
            "Cultivator killed in response must still pump Bear by LKI power 3 (2+3 = 5)"
        );
    });
}

#[test]
fn cluster3_walking_archive_upkeep_trigger_uses_lki_counters_after_destroyed() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let archive = compile_card(
            &vocab,
            "Walking Archive",
            "Artifact Creature \u{2014} Golem",
            Some("{3}"),
            Some(("1", "1")),
            "Defender (This creature can't attack.)\nThis creature enters with a +1/+1 counter on it.\nAt the beginning of each player's upkeep, that player draws a card for each +1/+1 counter on this creature.\n{2}{W}{U}: Put a +1/+1 counter on this creature.",
        );
        let murder = compile_card(
            &vocab,
            "Murder",
            "Instant",
            Some("{1}{B}{B}"),
            None,
            "Destroy target creature.",
        );
        let swamp = compile_card(&vocab, "Swamp", "Basic Land \u{2014} Swamp", None, None, "");
        let mut game = start_game_with_setup(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::Untap,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: archive,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: murder,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: swamp.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: swamp.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: swamp,
                },
            ],
            &[],
            |g| {
                let archive_id = oid(g, CardId(1));
                g.seed_permanent_counter(archive_id, CounterKind::PlusOne, 2.into())
            },
        );
        let archive_id = oid(&game, CardId(1));

        // Advance from Untap into Upkeep (triggers Walking Archive).
        game = pass_until_decision_or_step(game, Step::Upkeep);
        assert_eq!(game.turn().expect("turn").position().step, Step::Upkeep);
        assert!(
            !game.execution().window().entries().is_empty(),
            "Walking Archive upkeep trigger must be on the stack"
        );

        let hand_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();

        // Alice passes, Bob taps 3 Swamps and casts Murder targeting Walking Archive in response.
        game = advance(game, ALICE, GameCommand::Pass);
        for cid in [CardId(3), CardId(4), CardId(5)] {
            let swamp_id = oid(&game, cid);
            game = advance(
                game,
                BOB,
                GameCommand::ActivateMana {
                    source: swamp_id,
                    ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
                },
            );
        }
        let murder_id = oid(&game, CardId(2));
        game = advance(
            game,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(archive_id),
                payment: mana_payment(&[(ManaType::Black, 3)]),
            },
        );
        game = resolve_stack(game);

        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after,
            hand_before + 2,
            "Destroying Walking Archive in response to its upkeep trigger must still draw 2 cards via LKI"
        );
    });
}

#[test]
fn cluster3_rhovanion_rampager_dies_trigger_amasses_lki_power() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let rampager = compile_card(
            &vocab,
            "Rhovanion Rampager",
            "Creature \u{2014} Wolf",
            Some("{2}{B}"),
            Some(("3", "2")),
            "Whenever this creature attacks, you may sacrifice another creature. If you do, put a number of +1/+1 counters on this creature equal to the sacrificed creature's power.\nWhen this creature dies, amass Goblins X, where X is this creature's power. (Put X +1/+1 counters on an Army you control. It's also a Goblin. If you don't control an Army, create a 0/0 black Goblin Army creature token first.)",
        );
        let murder = compile_card(
            &vocab,
            "Murder",
            "Instant",
            Some("{1}{B}{B}"),
            None,
            "Destroy target creature.",
        );
        let mut game = start_game_with_setup(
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
                    program: rampager,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: murder,
                },
            ],
            &[(ALICE, ManaType::Black, 3)],
            |g| {
                let ramp_id = oid(g, CardId(1));
                g.seed_permanent_counter(ramp_id, CounterKind::PlusOne, 3.into())
            },
        );
        let ramp_id = oid(&game, CardId(1));
        let murder_id = oid(&game, CardId(2));

        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(ramp_id),
                payment: mana_payment(&[(ManaType::Black, 3)]),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let army = eval
            .objects
            .values()
            .find(|o| o.zone == ObjectZone::Battlefield && o.controller == Some(ALICE))
            .expect("Goblin Army token must exist on battlefield after Rhovanion Rampager dies");
        assert_eq!(
            army.power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone()),
            Some(RulesInteger::from(6)),
            "Rhovanion Rampager dying at 6/5 must amass a 6/6 Goblin Army via LKI"
        );
    });
}

#[test]
fn cluster3_vrestin_etb_trigger_reads_spell_chosen_x() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let vrestin = compile_card(
            &vocab,
            "Vrestin, Menoptra Leader",
            "Legendary Creature \u{2014} Alien Insect Scout",
            Some("{X}{G}{G}{W}"),
            Some(("0", "0")),
            "Flying\nVrestin enters with X +1/+1 counters on it.\nWhen Vrestin enters, create X 1/1 green and white Alien Insect creature tokens with flying.\nWhenever you attack with one or more Insects, put a +1/+1 counter on each of them.",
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
                program: vrestin,
            }],
            &[(ALICE, ManaType::Green, 5), (ALICE, ManaType::White, 1)],
        );
        let mut payment = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Green, 5), (ManaType::White, 1)])),
            ..Default::default()
        };
        payment.chosen_x = Some(RulesInteger::from(3));
        let vrestin_spell = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: vrestin_spell,
                target: None,
                payment,
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let insect_tokens = eval
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield
                    && o.controller == Some(ALICE)
                    && o.has_type(CardType::Creature)
                    && game
                        .execution()
                        .window()
                        .cards()
                        .get(o.object)
                        .is_some_and(|g| g.card_id().is_none())
            })
            .count();
        assert_eq!(
            insect_tokens, 3,
            "Casting Vrestin with X=3 must create 3 Insect tokens on ETB"
        );
    });
}

#[test]
fn cluster3_zurgo_stormrender_ltb_reads_attacking_lki() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let zurgo = compile_card(
            &vocab,
            "Zurgo Stormrender",
            "Legendary Creature \u{2014} Orc Warrior",
            Some("{R}{W}{B}"),
            Some(("3", "3")),
            "Mobilize 1 (Whenever this creature attacks, create a tapped and attacking 1/1 red Warrior creature token. Sacrifice it at the beginning of the next end step.)\nWhenever a creature token you control leaves the battlefield, draw a card if it was attacking. Otherwise, each opponent loses 1 life.",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let mountain = compile_card(
            &vocab,
            "Mountain",
            "Basic Land \u{2014} Mountain",
            None,
            None,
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
                    program: zurgo,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: mountain,
                },
            ],
            &[],
        );
        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let zurgo_id = oid(&game, CardId(1));
        let d = game.pending_decision().expect("declare attackers");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: zurgo_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = resolve_stack(game);
        if let Some(d) = game.pending_decision()
            && matches!(d.frame(), RuleFrame::TokenDefender(_))
        {
            let did = d.id();
            game = advance(
                game,
                ALICE,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::TokenDefender(TargetRef::Player(BOB)),
                },
            );
            game = resolve_stack(game);
        }

        let token_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .objects
            .values()
            .find(|o| {
                o.zone == ObjectZone::Battlefield
                    && o.controller == Some(ALICE)
                    && o.has_type(CardType::Creature)
                    && o.object != zurgo_id
            })
            .expect("mobilize token")
            .object;

        let hand_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();

        let mtn_id = oid(&game, CardId(3));
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: mtn_id,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
            },
        );
        let bolt_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Object(token_id),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_stack(game);

        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after,
            hand_before - 1 + 1,
            "Killing an attacking Warrior token must make Zurgo draw a card via LKI attacking state"
        );
        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(20),
            "Bob must NOT lose 1 life when the leaving token was attacking"
        );
    });
}

// =========================================================================
// Cluster 4: and/or multi-type card selection
// =========================================================================

#[test]
fn cluster4_relentless_pursuit_allows_picking_both_creature_and_land() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let pursuit = compile_card(
            &vocab,
            "Relentless Pursuit",
            "Sorcery",
            Some("{2}{G}"),
            None,
            "Reveal the top four cards of your library. You may put a creature card and/or a land card from among them into your hand. Put the rest into your graveyard.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let forest = compile_card(
            &vocab,
            "Forest",
            "Basic Land \u{2014} Forest",
            None,
            None,
            "",
        );
        let bolt1 = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let bolt2 = bolt1.clone();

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
                    program: pursuit,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: forest,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bolt1,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bolt2,
                },
            ],
            &[(ALICE, ManaType::Green, 3)],
        );
        let pursuit_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: pursuit_id,
                payment: Some(mana_payment(&[(ManaType::Green, 3)])),
            },
        );
        game = resolve_stack(game);

        for _ in 0..10 {
            let Some(d) = game.pending_decision() else {
                break;
            };
            let did = d.id();
            match d.frame() {
                RuleFrame::OptionalEffect(opt) => {
                    let chooser = opt.chooser();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                        },
                    );
                }
                RuleFrame::PromptChoice(pc) => {
                    let chooser = pc.chooser;
                    let pick = match &pc.domain {
                        ResolvedPromptDomain::Objects {
                            candidates, max, ..
                        } => candidates.iter().copied().take(*max).collect(),
                        other => panic!("unexpected domain: {other:?}"),
                    };
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(pick)),
                        },
                    );
                }
                other => panic!("unexpected frame: {other:?}"),
            }
            game = resolve_stack(game);
        }

        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Hand(ALICE),
            "Creature card must be put into Alice's hand"
        );
        assert_eq!(
            obj(&game, CardId(3)).zone(),
            ObjectZone::Hand(ALICE),
            "Land card must ALSO be put into Alice's hand (and/or allows picking both)"
        );
        assert_eq!(
            obj(&game, CardId(4)).zone(),
            ObjectZone::Graveyard(ALICE),
            "Unchosen instant must go to graveyard"
        );
    });
}

// =========================================================================
// Cluster 5: Activated modal uniqueness (OncePerTurn / OncePerGame)
// =========================================================================

#[test]
fn cluster5_kargan_intimidator_enforces_once_per_turn_mode_uniqueness() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let intimidator = compile_card(
            &vocab,
            "Kargan Intimidator",
            "Creature \u{2014} Human Warrior",
            Some("{1}{R}"),
            Some(("3", "1")),
            "Cowards can't block Warriors.\n{1}: Choose one that hasn't been chosen this turn \u{2014}\n\u{2022} This creature gets +1/+1 until end of turn.\n\u{2022} Target creature becomes a Coward until end of turn.\n\u{2022} Target Warrior gains trample until end of turn.",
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
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: intimidator,
            }],
            &[(ALICE, ManaType::Red, 5)],
        );
        let src_id = oid(&game, CardId(1));
        let ability_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(src_id)
            .expect("intimidator")
            .printed_text
            .activated[0]
            .id;

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateModalAbility {
                source: src_id,
                ability: ability_id,
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: Vec::new(),
                }],
                payment: Some(mana_payment(&[(ManaType::Red, 1)])),
            },
        );
        game = resolve_stack(game);

        let repeat_err = try_advance(
            &game,
            ALICE,
            GameCommand::ActivateModalAbility {
                source: src_id,
                ability: ability_id,
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: Vec::new(),
                }],
                payment: Some(mana_payment(&[(ManaType::Red, 1)])),
            },
        );
        assert!(
            repeat_err.is_err(),
            "Kargan Intimidator must forbid repeating Mode 0 in the same turn"
        );

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateModalAbility {
                source: src_id,
                ability: ability_id,
                modes: vec![CastMode {
                    mode: 2,
                    target: Some(TargetRef::Object(src_id)),
                    targets: Vec::new(),
                }],
                payment: Some(mana_payment(&[(ManaType::Red, 1)])),
            },
        );
        game = resolve_stack(game);
        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert!(
            eval.get(src_id)
                .expect("src")
                .keywords
                .contains(&KeywordAbility::Trample)
        );
    });
}

#[test]
fn cluster5_three_bowls_of_porridge_enforces_once_per_game_mode_uniqueness() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let bowls = compile_card(
            &vocab,
            "Three Bowls of Porridge",
            "Artifact \u{2014} Food",
            Some("{2}"),
            None,
            "{2}, {T}: Choose one that hasn't been chosen \u{2014}\n\u{2022} This artifact deals 2 damage to target creature.\n\u{2022} Tap target creature.\n\u{2022} Sacrifice this artifact. You gain 3 life.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "4")),
            "",
        );
        let forest = compile_card(
            &vocab,
            "Forest",
            "Basic Land \u{2014} Forest",
            None,
            None,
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
                    program: bowls,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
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
            &[(ALICE, ManaType::Green, 2)],
        );
        let bowls_id = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        let ability_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(bowls_id)
            .expect("bowls")
            .printed_text
            .activated[0]
            .id;

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateModalAbility {
                source: bowls_id,
                ability: ability_id,
                modes: vec![CastMode {
                    mode: 1,
                    target: Some(TargetRef::Object(bear_id)),
                    targets: Vec::new(),
                }],
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        game = resolve_stack(game);

        // Advance to Alice's Turn 3 PrecombatMain so Three Bowls of Porridge untaps.
        for _ in 0..200 {
            if game.turn().expect("turn").position().number == 3
                && game.turn().expect("turn").position().step == Step::PrecombatMain
                && game.pending_decision().is_none()
            {
                break;
            }
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                match d.frame() {
                    RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                        let active = game.execution().window().active_player();
                        game = advance(
                            game,
                            active,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::DeclareAttackers(Vec::new()),
                            },
                        );
                    }
                    other => panic!("unexpected frame advancing to Turn 3: {other:?}"),
                }
            } else {
                let p = holder(&game);
                game = advance(game, p, GameCommand::Pass);
            }
        }
        assert_eq!(game.turn().expect("turn").position().number, 3);
        for cid in [CardId(3), CardId(4)] {
            let forest_id = oid(&game, cid);
            game = advance(
                game,
                ALICE,
                GameCommand::ActivateMana {
                    source: forest_id,
                    ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
                },
            );
        }

        let repeat_err = try_advance(
            &game,
            ALICE,
            GameCommand::ActivateModalAbility {
                source: oid(&game, CardId(1)),
                ability: ability_id,
                modes: vec![CastMode {
                    mode: 1,
                    target: Some(TargetRef::Object(oid(&game, CardId(2)))),
                    targets: Vec::new(),
                }],
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        assert!(
            repeat_err.is_err(),
            "Three Bowls of Porridge must forbid repeating Mode 1 across turns"
        );
    });
}

// =========================================================================
// Cluster 6: MDFC bolt-land, CR 205.1b type retention, Layer 6 ordering, & Un-set
// =========================================================================

#[test]
fn cluster6_mdfc_bolt_land_pay_life_consumes_choice_without_loop() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let mdfc = compile_two_face(
            &vocab,
            "Witch Enchanter // Witch-Blessed Meadow",
            "modal_dfc",
            (
                "Witch Enchanter",
                "Creature \u{2014} Human Warlock",
                Some("{3}{W}"),
                Some(("2", "2")),
                "When this creature enters, destroy target artifact or enchantment an opponent controls.",
            ),
            (
                "Witch-Blessed Meadow",
                "Land",
                None,
                None,
                "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {W}.",
            ),
        );
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mdfc.clone(),
            }],
            &[],
        );
        let land_id = oid(&game, CardId(1));
        game = advance(game, ALICE, GameCommand::PlayLand { land: land_id });
        let d = game.pending_decision().expect("entry choice prompt");
        assert!(
            matches!(d.frame(), RuleFrame::EntryChoice(_)),
            "Playing MDFC bolt-land must prompt for UnlessPayLife(3)"
        );
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        assert!(
            game.pending_decision().is_none(),
            "Replying PayLife(true) must complete land play without looping"
        );
        assert_eq!(obj(&game, CardId(1)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game, CardId(1)).tapped(), Some(false));
        assert_eq!(life_of(&game, ALICE), RulesInteger::from(17));

        let mut game2 = start_game(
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
        let land2_id = oid(&game2, CardId(1));
        game2 = advance(game2, ALICE, GameCommand::PlayLand { land: land2_id });
        let did2 = game2.pending_decision().expect("entry choice").id();
        game2 = advance(
            game2,
            ALICE,
            GameCommand::Reply {
                decision: did2,
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(false)),
            },
        );
        assert!(game2.pending_decision().is_none());
        assert_eq!(obj(&game2, CardId(1)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&game2, CardId(1)).tapped(), Some(true));
        assert_eq!(life_of(&game2, ALICE), RulesInteger::from(20));
    });
}

#[test]
fn cluster6_spike_tiller_still_a_land_preserves_artifact_card_type() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let tiller = compile_card(
            &vocab,
            "Spike Tiller",
            "Creature \u{2014} Spike",
            Some("{3}{G}{G}"),
            Some(("0", "0")),
            "This creature enters with three +1/+1 counters on it.\n{2}, Remove a +1/+1 counter from this creature: Put a +1/+1 counter on target creature.\n{2}, Remove a +1/+1 counter from this creature: Target land becomes a 2/2 creature that's still a land. Put a +1/+1 counter on it.",
        );
        let seat = compile_card(
            &vocab,
            "Seat of the Synod",
            "Artifact Land",
            None,
            None,
            "{T}: Add {U}.",
        );
        let mut game = start_game_with_setup(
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
                    program: tiller,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: seat,
                },
            ],
            &[(ALICE, ManaType::Green, 4)],
            |g| {
                let tiller_id = oid(g, CardId(1));
                g.seed_permanent_counter(tiller_id, CounterKind::PlusOne, 3.into())
            },
        );
        let tiller_id = oid(&game, CardId(1));
        let seat_id = oid(&game, CardId(2));
        let animate_id = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(tiller_id)
            .expect("tiller")
            .printed_text
            .activated[1]
            .id;

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: tiller_id,
                ability: animate_id,
                target: TargetRef::Object(seat_id),
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let animated = eval.get(seat_id).expect("seat");
        assert!(animated.has_type(CardType::Creature), "must be a Creature");
        assert!(animated.has_type(CardType::Land), "must still be a Land");
        assert!(
            animated.has_type(CardType::Artifact),
            "CR 205.1b: 'that's still a land' must retain existing Artifact card type"
        );
    });
}

#[test]
fn cluster6_sugar_coat_preserves_granted_food_ability_in_layer_6() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let sugar_coat = compile_card(
            &vocab,
            "Sugar Coat",
            "Enchantment \u{2014} Aura",
            Some("{2}{U}"),
            None,
            "Flash\nEnchant creature or Food\nEnchanted permanent is a colorless Food artifact with \"{2}, {T}, Sacrifice this artifact: You gain 3 life\" and loses all other card types and abilities.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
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
                    program: sugar_coat,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Blue, 5)],
        );
        let coat_id = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: coat_id,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Blue, 3)]),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let host = eval.get(bear_id).expect("enchanted bear");
        assert!(host.has_type(CardType::Artifact));
        assert!(!host.has_type(CardType::Creature));
        assert!(!host.keywords.contains(&KeywordAbility::Flying));
        assert!(
            !host.granted_activated.is_empty(),
            "Sugar Coat's LoseAllAbilities must NOT strip its own granted Food ability"
        );
    });
}

#[test]
fn cluster6_unset_acorn_cards_compile_and_execute_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cruciverbalist = compile_card_with_flag(
            &vocab,
            "Goblin Cruciverbalist",
            "Creature \u{2014} Goblin Wizard Guest",
            Some("{2}{R}"),
            Some(("1", "4")),
            "Haste\nWhen this creature enters, create a colorless artifact token named your choice of A, E, I, O, or U.\nWhenever this creature attacks, using the first letters of the names of permanents you control, spell a word you haven't spelled this game. It gets +1/+0 until end of turn for each letter in that word.",
            false,
        );
        let scavenger_hunt = compile_card_with_flag(
            &vocab,
            "Scavenger Hunt",
            "Artifact \u{2014} Attraction",
            None,
            None,
            "Visit \u{2014} Choose \"a weapon,\" \"five or more creatures,\" or \"words or numbers\" at random. You have ten seconds to search your library and reveal a card with the chosen item in its art. If you do, claim the prize Then shuffle.\nPrize \u{2014} You get {TK}{TK}, then you may put a sticker on a nonland permanent you own. Sacrifice this Attraction and open an Attraction.",
            false,
        );
        let nocturno = compile_card_with_flag(
            &vocab,
            "Nocturno of Myra's Marvels",
            "Legendary Creature \u{2014} Vampire Performer",
            Some("{2}{B}{B}"),
            Some(("2", "2")),
            "As Nocturno of Myra's Marvels enters, choose a word with five or more letters.\nWhenever you cast a spell with the chosen word in its rules text, you draw a card and you lose 2 life.\nPartner (You can have two commanders if both have partner.)",
            false,
        );
        assert!(
            !scavenger_hunt.triggered.is_empty()
                || !scavenger_hunt.activated.is_empty()
                || scavenger_hunt.permanent().is_some(),
            "Unfinity Attraction Scavenger Hunt must compile cleanly with Tabletop Honor System enabled"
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
                    program: nocturno,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: cruciverbalist,
                },
            ],
            &[(ALICE, ManaType::Black, 4), (ALICE, ManaType::Red, 3)],
        );
        let nocturno_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: nocturno_id,
                payment: Some(mana_payment(&[(ManaType::Black, 4)])),
            },
        );
        game = resolve_stack(game);
        if let Some(d) = game.pending_decision()
            && let RuleFrame::PromptChoice(pc) = d.frame()
        {
            let did = d.id();
            let chooser = pc.chooser;
            game = advance(
                game,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Text(
                        "target".to_string(),
                    )),
                },
            );
        }
        game = resolve_stack(game);
        assert_eq!(
            obj(&game, CardId(1)).zone(),
            ObjectZone::Battlefield,
            "Nocturno of Myra's Marvels must enter the battlefield after interactive word choice"
        );
    });
}
