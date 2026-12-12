//! Live `GameState` E2E regression and re-verification suite for Phase 3 Stage 3 bug burn-down
//! and Tier 1/2 silent-demotion auditing:
//!
//! 1. **Prepare spell-copy casting**: `Maelstrom Artisan // Rocket Volley` and
//!    `Adventurous Eater // Have a Bite` (targeting both itself and another creature without
//!    `Trigger(InvalidWorld)` or `IllegalTarget`).
//! 2. **`BindVariable` counter-mutation deferral**: `Anim Pakal, Thousandth Moon` puts a +1/+1
//!    counter on itself BEFORE binding X, creating 1 Gnome token on first attack (CR 608.2h).
//! 3. **`TriggerSubject` vs `Source` counter checks**: `Weatherlight Compleated` draws at 7+
//!    phyresis counters instead of scrying, and `The Emperor of Palamecia // The Lord Master of Hell`
//!    transforms at 3+ +1/+1 counters.
//! 4. **`Cycling {X}` & Cycling triggers**: `Rampaging War Mammoth` activates via
//!    `GameCommand::CycleWithX` with `X=2` to destroy 2 target artifacts; `Curator of Mysteries`
//!    triggers once when cycling another card.
//! 5. **Interactive `as_enters_body` prompt execution, `ProhibitCasting` chosen-number filter &
//!    chosen-name activation restrictions**: `Sanctum Prelate` prompts for a chosen number and
//!    blocks ONLY noncreature spells of that MV; `Sorcerous Spyglass` prompts for a card name and
//!    blocks non-mana activated abilities; `Phyrexian Revoker` blocks mana abilities of the chosen
//!    card name; `Archangel of Strife` prompts each player for War vs Peace.
//! 6. **CR 603.2 / 603.2c life-loss & delayed-trigger batching**: `Ob Nixilis, Captive Kingpin`
//!    does NOT trigger on 3-life loss and triggers ONCE when two opponents simultaneously lose 1
//!    life; `Aphelia, Viper Whisperer` delayed trigger batches 2 Snakes dealing combat damage into
//!    ONE half-life-loss trigger per damaged player.
//! 7. **Live re-verification of prior systemic fixes**: `Eluge, the Shoreless Sea` flood counter
//!    and CDA without stack overflow; `Aetherstorm Roc` `AnyOf` ETB energy trigger without stack
//!    overflow; `Bulwark Ox` `attacks while saddled` resolving even if sacrificed in response;
//!    `Syr Konrad, the Grim` triggering on own graveyard leave and NOT opponent graveyard leave.
//! 8. **Tier 1/2 silent-demotion live audit**: `Lava Coil`, `Phantom Nomad`, `Village Rites`,
//!    `Final Flourish` (kicker sacrifice), `Glistener Elf` (Infect), `Akrasan Squire` (Exalted),
//!    and `Stormblood Berserker` (Bloodthirst 2).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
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
    let mut members = vec![
        "Angel",
        "Assassin",
        "Bear",
        "Berserker",
        "Bird",
        "Cleric",
        "Demon",
        "Druid",
        "Elemental",
        "Elephant",
        "Elf",
        "Fish",
        "Gnome",
        "Goblin",
        "Gorgon",
        "Horror",
        "Human",
        "Knight",
        "Minotaur",
        "Mount",
        "Noble",
        "Nomad",
        "Ooze",
        "Ox",
        "Phyrexian",
        "Snake",
        "Soldier",
        "Sorcerer",
        "Sphinx",
        "Spirit",
        "Vehicle",
        "Warlock",
        "Warrior",
        "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("phase3-stage3-burndown".into(), [31u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000031".to_string()),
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
        program_evidence: "phase3-stage3-burndown",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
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
        oracle_id: Some("00000000-0000-0000-0000-000000000032".to_string()),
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
        program_evidence: "phase3-stage3-burndown",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {full_name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {full_name}: {e:?}"));
    program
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
        "phase3-stage3-burndown".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "phase3-stage3-burndown-v1".into(),
        "phase3-stage3-burndown".into(),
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
        GameId(9300),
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

fn pass_both_until_empty_stack(mut game: GameState) -> GameState {
    for _ in 0..40 {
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

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn prepare_maelstrom_artisan_and_adventurous_eater_cast_copies_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let artisan = compile_two_face(
            &vocab,
            "Maelstrom Artisan // Rocket Volley",
            "prepare",
            (
                "Maelstrom Artisan",
                "Creature \u{2014} Minotaur Sorcerer",
                Some("{1}{R}{R}"),
                Some(("3", "2")),
                "Haste\nThis creature enters prepared. (While it's prepared, you may cast a copy of its spell. Doing so unprepares it.)",
            ),
            (
                "Rocket Volley",
                "Sorcery",
                Some("{1}{R}"),
                None,
                "Destroy target nonbasic land.",
            ),
        );
        let eater = compile_two_face(
            &vocab,
            "Adventurous Eater // Have a Bite",
            "prepare",
            (
                "Adventurous Eater",
                "Creature \u{2014} Human Warlock",
                Some("{2}{B}"),
                Some(("3", "2")),
                "This creature enters prepared. (While it's prepared, you may cast a copy of its spell. Doing so unprepares it.)",
            ),
            (
                "Have a Bite",
                "Sorcery",
                Some("{B}"),
                None,
                "Put a +1/+1 counter on target creature. You gain 1 life.",
            ),
        );
        let nonbasic = compile_card(
            &vocab,
            "Command Tower",
            "Land",
            None,
            None,
            "{T}: Add one mana of any color in your commander's color identity.",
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
                    program: artisan,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: eater,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: nonbasic,
                },
            ],
            &[(ALICE, ManaType::Red, 5), (ALICE, ManaType::Black, 4)],
        );

        // Cast Maelstrom Artisan so it enters prepared, then cast its Rocket Volley copy
        // targeting Bob's nonbasic land.
        let artisan_hand_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: artisan_hand_id,
                payment: Some(mana_payment(&[(ManaType::Red, 3)])),
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(obj(&game, CardId(1)).zone(), ObjectZone::Battlefield);

        let artisan_id = oid(&game, CardId(1));
        let tower_id = oid(&game, CardId(3));
        let mut prep_pay = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Red, 2)])),
            ..Default::default()
        };
        prep_pay.prepare = true;
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: artisan_id,
                target: Some(TargetRef::Object(tower_id)),
                payment: prep_pay,
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(
            obj(&game, CardId(1)).zone(),
            ObjectZone::Battlefield,
            "Maelstrom Artisan must stay on the battlefield after casting its prepared spell copy"
        );
        assert_eq!(
            obj(&game, CardId(3)).zone(),
            ObjectZone::Graveyard(BOB),
            "Rocket Volley copy must destroy Bob's nonbasic land"
        );

        // Now cast Adventurous Eater so it enters prepared, then cast Have a Bite targeting
        // Adventurous Eater ITSELF!
        let eater_hand_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: eater_hand_id,
                payment: Some(mana_payment(&[(ManaType::Black, 3)])),
            },
        );
        game = pass_both_until_empty_stack(game);
        let eater_id = oid(&game, CardId(2));
        let mut eater_prep = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Black, 1)])),
            ..Default::default()
        };
        eater_prep.prepare = true;
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: eater_id,
                target: Some(TargetRef::Object(eater_id)),
                payment: eater_prep,
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Battlefield,
            "Adventurous Eater must stay on the battlefield"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(oid(&game, CardId(2)), CounterKind::PlusOne),
            RulesInteger::from(1),
            "Have a Bite targeting Adventurous Eater itself must add a +1/+1 counter"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(21)),
            "Have a Bite must gain Alice 1 life"
        );
    });
}

#[test]
fn anim_pakal_adds_counter_before_binding_x_for_gnome_tokens() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let anim_pakal = compile_card(
            &vocab,
            "Anim Pakal, Thousandth Moon",
            "Legendary Creature \u{2014} Human Soldier",
            Some("{1}{R}{W}"),
            Some(("1", "2")),
            "Whenever you attack with one or more non-Gnome creatures, put a +1/+1 counter on Anim Pakal, then create X 1/1 colorless Gnome artifact creature tokens that are tapped and attacking, where X is the number of +1/+1 counters on Anim Pakal.",
        );
        let bears = compile_card(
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
            Step::DeclareAttackers,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: anim_pakal,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears,
                },
            ],
            &[],
        );

        let decision = game.pending_decision().expect("declare attackers prompt");
        let decision_id = decision.id();
        assert!(matches!(
            decision.frame(),
            RuleFrame::Combat(CombatDecision::Attackers(_))
        ));
        let bears_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: decision_id,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: bears_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        // Resolve Anim Pakal's trigger (and accept any token defender choice if prompted).
        for _ in 0..24 {
            if let Some(d) = game.pending_decision() {
                let id = d.id();
                let chooser = d.chooser();
                if let RuleFrame::TokenDefender(_) = d.frame() {
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: id,
                            choice: DecisionReply::TokenDefender(TargetRef::Player(BOB)),
                        },
                    );
                    continue;
                }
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

        assert_eq!(
            game.execution()
                .permanent_counter_count(oid(&game, CardId(1)), CounterKind::PlusOne),
            RulesInteger::from(1),
            "Anim Pakal must have 1 +1/+1 counter"
        );
        let gnome_tokens = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield && o.is_token() && o.controller() == Some(ALICE)
            })
            .count();
        assert_eq!(
            gnome_tokens, 1,
            "Anim Pakal must create 1 Gnome token on first attack (after putting its +1/+1 counter)"
        );
    });
}

#[test]
fn weatherlight_compleated_and_emperor_of_palamecia_check_source_counters() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let weatherlight = compile_card(
            &vocab,
            "Weatherlight Compleated",
            "Legendary Artifact \u{2014} Vehicle",
            Some("{2}"),
            Some(("5", "5")),
            "Flying\nAs long as Weatherlight Compleated has four or more phyresis counters on it, it's a Phyrexian creature in addition to its other types.\nWhenever a creature you control dies, put a phyresis counter on Weatherlight Compleated. Then draw a card if it has seven or more phyresis counters on it. If it doesn't, scry 1.",
        );
        let bears = compile_card(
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
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: weatherlight,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            &[(ALICE, ManaType::Red, 1)],
        );

        // Seed 6 phyresis counters on Weatherlight Compleated; dying Bears adds the 7th,
        // which MUST draw a card (not scry 1).
        let phyresis = CounterKind::from_oracle_label("phyresis").expect("phyresis counter");
        let wl_id = oid(&game, CardId(1));
        game.seed_permanent_counter(wl_id, phyresis, 6.into())
            .expect("seed 6 phyresis counters");
        let hand_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();

        let bears_id = oid(&game, CardId(2));
        let bolt_id = oid(&game, CardId(3));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Object(bears_id),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = pass_both_until_empty_stack(game);

        assert!(
            game.pending_decision().is_none(),
            "Weatherlight Compleated at 7 phyresis counters must draw a card, not open a Scry prompt"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(oid(&game, CardId(1)), phyresis),
            RulesInteger::from(7)
        );
        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after, hand_before,
            "casting Bolt (-1) + drawing from Weatherlight (+1) must leave Alice with same hand size"
        );

        // Part 2: The Emperor of Palamecia // The Lord Master of Hell transforms on its 3rd +1/+1 counter.
        let emperor = compile_two_face(
            &vocab,
            "The Emperor of Palamecia // The Lord Master of Hell",
            "transform",
            (
                "The Emperor of Palamecia",
                "Legendary Creature \u{2014} Human Noble Wizard",
                Some("{U}{R}"),
                Some(("2", "2")),
                "{T}: Add {U} or {R}. Spend this mana only to cast a noncreature spell.\nWhenever you cast a noncreature spell, if at least four mana was spent to cast it, put a +1/+1 counter on The Emperor of Palamecia. Then if it has three or more +1/+1 counters on it, transform it.",
            ),
            (
                "The Lord Master of Hell",
                "Legendary Creature \u{2014} Demon Noble Wizard",
                None,
                Some(("3", "3")),
                "Starfall \u{2014} Whenever The Lord Master of Hell attacks, it deals X damage to each opponent, where X is the number of noncreature, nonland cards in your graveyard.",
            ),
        );
        let divination = compile_card(
            &vocab,
            "Concentrate",
            "Sorcery",
            Some("{2}{U}{U}"),
            None,
            "Draw three cards.",
        );
        let mut game2 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(10),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: emperor,
                },
                SeedCard {
                    card: CardId(11),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: divination,
                },
            ],
            &[(ALICE, ManaType::Blue, 4)],
        );
        game2
            .seed_permanent_counter(oid(&game2, CardId(10)), CounterKind::PlusOne, 2.into())
            .expect("seed 2 +1/+1 counters");
        let spell11 = oid(&game2, CardId(11));
        game2 = advance(
            game2,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell11,
                payment: Some(mana_payment(&[(ManaType::Blue, 4)])),
            },
        );
        game2 = pass_both_until_empty_stack(game2);
        assert!(
            obj(&game2, CardId(10)).transformed(),
            "The Emperor of Palamecia must transform into The Lord Master of Hell upon reaching 3 +1/+1 counters"
        );
    });
}

#[test]
fn cycling_x_rampaging_war_mammoth_and_curator_of_mysteries() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let mammoth = compile_card(
            &vocab,
            "Rampaging War Mammoth",
            "Creature \u{2014} Elephant",
            Some("{5}{R}{R}"),
            Some(("9", "7")),
            "Trample\nCycling {X}{2}{R} ({X}{2}{R}, Discard this card: Draw a card.)\nWhen you cycle this card, destroy up to X target artifacts.",
        );
        let curator = compile_card(
            &vocab,
            "Curator of Mysteries",
            "Creature \u{2014} Sphinx",
            Some("{2}{U}{U}"),
            Some(("4", "4")),
            "Flying\nWhenever you cycle or discard another card, scry 1.\nCycling {U} ({U}, Discard this card: Draw a card.)",
        );
        let sol_ring_a = compile_card(&vocab, "Sol Ring A", "Artifact", Some("{1}"), None, "");
        let sol_ring_b = compile_card(&vocab, "Sol Ring B", "Artifact", Some("{1}"), None, "");

        let cyc_ab = mammoth.activated[0].id;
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
                    program: mammoth,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: curator,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: sol_ring_a,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: sol_ring_b,
                },
            ],
            &[(ALICE, ManaType::Red, 5)],
        );

        let art_a = oid(&game, CardId(3));
        let art_b = oid(&game, CardId(4));
        // Cycle Rampaging War Mammoth with X=2 (total cost {2}{2}{R} = {4}{R}).
        let mammoth_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CycleWithX {
                source: mammoth_id,
                ability: cyc_ab,
                chosen_x: 2.into(),
                payment: Some(mana_payment(&[(ManaType::Red, 5)])),
            },
        );

        let mut saw_scry = false;
        let mut saw_two_target_bounds = false;
        for _ in 0..24 {
            if let Some(d) = game.pending_decision() {
                let id = d.id();
                let chooser = d.chooser();
                match d.frame() {
                    RuleFrame::Triggers(order) => {
                        let instances = order.instances().to_vec();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: id,
                                choice: DecisionReply::OrderTriggers(instances),
                            },
                        );
                    }
                    RuleFrame::TriggerTarget(frame) => {
                        assert_eq!(
                            frame.permanent_target_bounds(),
                            Some((0, 2)),
                            "Cycling X=2 must propagate (0, 2) target bounds to Rampaging War Mammoth's trigger"
                        );
                        saw_two_target_bounds = true;
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: id,
                                choice: DecisionReply::TriggerPermanentTargets(vec![
                                    TargetRef::Object(art_a),
                                    TargetRef::Object(art_b),
                                ]),
                            },
                        );
                    }
                    RuleFrame::LibraryTop(frame) => {
                        saw_scry = true;
                        let dom = frame.domain_top_first().to_vec();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: id,
                                choice: DecisionReply::LibraryTop(
                                    spellwake_engine::effects::LibraryTopReply::Scry {
                                        top_first: dom,
                                        bottom_top_first: vec![],
                                    },
                                ),
                            },
                        );
                    }
                    other => panic!("unexpected decision during Cycling X test: {other:?}"),
                }
                continue;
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

        assert!(
            saw_two_target_bounds,
            "must prompt for up to 2 artifact targets"
        );
        assert!(
            saw_scry,
            "Curator of Mysteries must trigger Scry 1 when Rampaging War Mammoth is cycled"
        );
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Graveyard(BOB));
        assert_eq!(obj(&game, CardId(4)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn as_enters_body_interactive_prompts_sanctum_prelate_spyglass_and_archangel() {
    with_large_stack(|| {
        let vocab = test_vocab();

        // 1. Sanctum Prelate: prompts for a number (choose 1), then blocks MV 1 Bolt while
        //    allowing MV 2 Shock-like sorcery AND MV 1 creature!
        let prelate = compile_card(
            &vocab,
            "Sanctum Prelate",
            "Creature \u{2014} Human Cleric",
            Some("{1}{W}{W}"),
            Some(("2", "2")),
            "As this creature enters, choose a number.\nNoncreature spells with mana value equal to the chosen number can't be cast.",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let div = compile_card(
            &vocab,
            "Night's Whisper",
            "Sorcery",
            Some("{1}{B}"),
            None,
            "You draw two cards and you lose 2 life.",
        );
        let elf = compile_card(
            &vocab,
            "Savannah Lions",
            "Creature \u{2014} Human",
            Some("{W}"),
            Some(("2", "1")),
            "",
        );
        let mut g1 = start_game(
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
                    program: prelate,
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
                    destination: ObjectDestination::Hand,
                    program: div,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: elf,
                },
            ],
            &[
                (ALICE, ManaType::White, 4),
                (ALICE, ManaType::Red, 1),
                (ALICE, ManaType::Black, 2),
            ],
        );
        let prelate_id = oid(&g1, CardId(1));
        g1 = advance(
            g1,
            ALICE,
            GameCommand::CastUntargeted {
                spell: prelate_id,
                payment: Some(mana_payment(&[(ManaType::White, 3)])),
            },
        );
        g1 = pass_both_until_empty_stack(g1);
        let d = g1
            .pending_decision()
            .expect("Sanctum Prelate must suspend with PromptChoice(Number)");
        assert!(matches!(
            d.frame(),
            RuleFrame::PromptChoice(f) if matches!(f.domain, ResolvedPromptDomain::Number { .. })
        ));
        let did = d.id();
        g1 = advance(
            g1,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Number(1.into())),
            },
        );
        assert_eq!(obj(&g1, CardId(1)).zone(), ObjectZone::Battlefield);

        // MV 1 noncreature (Lightning Bolt) MUST be rejected!
        let bolt_err = try_advance(
            &g1,
            ALICE,
            GameCommand::CastPaid {
                spell: oid(&g1, CardId(2)),
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        assert!(
            bolt_err.is_err(),
            "Sanctum Prelate (chosen=1) must forbid casting MV 1 noncreature spell"
        );
        // MV 2 noncreature (Night's Whisper) MUST be legal!
        let whisper_id = oid(&g1, CardId(3));
        g1 = advance(
            g1,
            ALICE,
            GameCommand::CastUntargeted {
                spell: whisper_id,
                payment: Some(mana_payment(&[(ManaType::Black, 2)])),
            },
        );
        g1 = pass_both_until_empty_stack(g1);
        assert_eq!(obj(&g1, CardId(3)).zone(), ObjectZone::Graveyard(ALICE));
        // MV 1 creature (Savannah Lions) MUST also be legal!
        let lions_id = oid(&g1, CardId(4));
        g1 = advance(
            g1,
            ALICE,
            GameCommand::CastUntargeted {
                spell: lions_id,
                payment: Some(mana_payment(&[(ManaType::White, 1)])),
            },
        );
        g1 = pass_both_until_empty_stack(g1);
        assert_eq!(obj(&g1, CardId(4)).zone(), ObjectZone::Battlefield);

        // 2. Archangel of Strife: prompts EACH player for War vs Peace; Alice chooses War (+3/+0)
        //    and Bob chooses Peace (+0/+3).
        let archangel = compile_card(
            &vocab,
            "Archangel of Strife",
            "Creature \u{2014} Angel",
            Some("{5}{W}{W}"),
            Some(("6", "6")),
            "Flying\nAs this creature enters, each player chooses war or peace.\nCreatures controlled by players who chose war get +3/+0.\nCreatures controlled by players who chose peace get +0/+3.",
        );
        let bear_a = compile_card(
            &vocab,
            "Grizzly Bears A",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let bear_b = compile_card(
            &vocab,
            "Grizzly Bears B",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mut g2 = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(20),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: archangel,
                },
                SeedCard {
                    card: CardId(21),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear_a,
                },
                SeedCard {
                    card: CardId(22),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear_b,
                },
            ],
            &[(ALICE, ManaType::White, 7)],
        );
        let archangel_id = oid(&g2, CardId(20));
        g2 = advance(
            g2,
            ALICE,
            GameCommand::CastUntargeted {
                spell: archangel_id,
                payment: Some(mana_payment(&[(ManaType::White, 7)])),
            },
        );
        g2 = pass_both_until_empty_stack(g2);
        // Alice chooses option 0 (war), Bob chooses option 1 (peace).
        let mut prompted_seats = Vec::new();
        while let Some(d) = g2.pending_decision() {
            let did = d.id();
            let chooser = d.chooser();
            assert!(matches!(
                d.frame(),
                RuleFrame::PromptChoice(f) if matches!(f.domain, ResolvedPromptDomain::Options { .. })
            ));
            prompted_seats.push(chooser);
            let idx = if chooser == ALICE { 0u8 } else { 1u8 };
            g2 = advance(
                g2,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![idx])),
                },
            );
        }
        assert_eq!(
            prompted_seats,
            vec![ALICE, BOB],
            "Archangel of Strife must prompt both Alice and Bob interactively"
        );
        let eval2 = g2.execution().evaluated_characteristics().expect("eval");
        let pt_a = &eval2
            .get(oid(&g2, CardId(21)))
            .expect("bear a")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived;
        let pt_b = &eval2
            .get(oid(&g2, CardId(22)))
            .expect("bear b")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived;
        assert_eq!(
            (pt_a.power.clone(), pt_a.toughness.clone()),
            (5.into(), 2.into())
        );
        assert_eq!(
            (pt_b.power.clone(), pt_b.toughness.clone()),
            (2.into(), 5.into())
        );

        // 3. Sorcerous Spyglass: prompts for CardName interactively!
        let spyglass = compile_card(
            &vocab,
            "Sorcerous Spyglass",
            "Artifact",
            Some("{2}"),
            None,
            "As this artifact enters, look at an opponent's hand, then choose any card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
        );
        let pinger = compile_card(
            &vocab,
            "Prodigal Pyromancer",
            "Creature \u{2014} Human Wizard",
            Some("{2}{R}"),
            Some(("1", "1")),
            "{T}: This creature deals 1 damage to any target.",
        );
        let ping_ab = pinger.activated[0].id;
        let mut g3 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(30),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spyglass,
                },
                SeedCard {
                    card: CardId(31),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: pinger,
                },
            ],
            &[(ALICE, ManaType::Colourless, 2)],
        );
        let spyglass_id = oid(&g3, CardId(30));
        g3 = advance(
            g3,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spyglass_id,
                payment: Some(mana_payment(&[(ManaType::Colourless, 2)])),
            },
        );
        g3 = pass_both_until_empty_stack(g3);
        let mut saw_card_name_prompt = false;
        while let Some(d) = g3.pending_decision() {
            let did = d.id();
            let chooser = d.chooser();
            let reply = match d.frame() {
                RuleFrame::PromptChoice(f) => match &f.domain {
                    ResolvedPromptDomain::CardName { .. } => {
                        saw_card_name_prompt = true;
                        PromptChoiceReply::CardName("Prodigal Pyromancer".to_owned())
                    }
                    ResolvedPromptDomain::Players { candidates, .. } => {
                        PromptChoiceReply::Players(vec![candidates[0]])
                    }
                    other => panic!("unexpected Spyglass prompt domain: {other:?}"),
                },
                other => panic!("unexpected Spyglass frame: {other:?}"),
            };
            g3 = advance(
                g3,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::PromptChoice(reply),
                },
            );
        }
        assert!(
            saw_card_name_prompt,
            "Sorcerous Spyglass must prompt interactively for a card name"
        );
        // Pass to Bob and verify Prodigal Pyromancer's non-mana activation is locked out!
        g3 = advance(g3, ALICE, GameCommand::Pass);
        let ping_err = try_advance(
            &g3,
            BOB,
            GameCommand::ActivateAbility {
                source: oid(&g3, CardId(31)),
                ability: ping_ab,
                target: TargetRef::Player(ALICE),
                payment: None,
            },
        );
        assert!(
            ping_err.is_err(),
            "Sorcerous Spyglass naming Prodigal Pyromancer must block its non-mana activated ability"
        );
    });
}

#[test]
fn ob_nixilis_exact_one_life_and_multi_opponent_batching() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ob = compile_card(
            &vocab,
            "Ob Nixilis, Captive Kingpin",
            "Legendary Creature \u{2014} Demon",
            Some("{2}{B}{R}"),
            Some(("4", "3")),
            "Flying, trample\nWhenever one or more opponents each lose exactly 1 life, put a +1/+1 counter on Ob Nixilis. Exile the top card of your library. Until your next end step, you may play that card.",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let ping_all = compile_card(
            &vocab,
            "Syphon Soul",
            "Sorcery",
            Some("{1}{B}"),
            None,
            "Each opponent loses 1 life.",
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
                    program: ob,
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
                    destination: ObjectDestination::Hand,
                    program: ping_all,
                },
            ],
            &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Black, 2)],
        );

        // 1. Dealing 3 damage to Bob must NOT put any Ob Nixilis trigger on the stack!
        let bolt_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        // Pass all three players to resolve Bolt.
        game = advance(game, ALICE, GameCommand::Pass);
        game = advance(game, BOB, GameCommand::Pass);
        game = advance(game, CAROL, GameCommand::Pass);
        assert!(
            game.execution().window().entries().is_empty(),
            "Ob Nixilis must NOT put a spurious trigger on the stack when an opponent loses 3 life"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(oid(&game, CardId(1)), CounterKind::PlusOne),
            RulesInteger::from(0)
        );

        // 2. "Each opponent loses 1 life" in 3-player game must produce EXACTLY ONE batched trigger!
        let syphon_id = oid(&game, CardId(3));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: syphon_id,
                payment: Some(mana_payment(&[(ManaType::Black, 2)])),
            },
        );
        game = advance(game, ALICE, GameCommand::Pass);
        game = advance(game, BOB, GameCommand::Pass);
        game = advance(game, CAROL, GameCommand::Pass);
        assert_eq!(
            game.execution().window().entries().len(),
            1,
            "Ob Nixilis must trigger ONCE when two opponents simultaneously lose 1 life"
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(
            game.execution()
                .permanent_counter_count(oid(&game, CardId(1)), CounterKind::PlusOne),
            RulesInteger::from(1),
            "Ob Nixilis must receive exactly 1 +1/+1 counter from the batched trigger"
        );
    });
}

#[test]
fn aphelia_delayed_trigger_batches_two_snakes_into_one_trigger() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let aphelia = compile_card(
            &vocab,
            "Aphelia, Viper Whisperer",
            "Legendary Creature \u{2014} Gorgon Assassin",
            Some("{1}{B}"),
            Some(("1", "3")),
            "Deathtouch\nWhenever Aphelia attacks, you may pay {1}{B/G}. If you do, create a 1/1 black Snake creature token with deathtouch.\n{4}{B}: Until end of turn, whenever one or more Gorgons and/or Snakes you control deal combat damage to a player, that player loses half their life, rounded up.",
        );
        let snake_a = compile_card(
            &vocab,
            "Snake A",
            "Creature \u{2014} Snake",
            Some("{G}"),
            Some(("1", "1")),
            "",
        );
        let snake_b = compile_card(
            &vocab,
            "Snake B",
            "Creature \u{2014} Snake",
            Some("{G}"),
            Some(("1", "1")),
            "",
        );
        let aphelia_ab = aphelia.activated[0].id;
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
                    program: aphelia,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: snake_a,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: snake_b,
                },
            ],
            &[(ALICE, ManaType::Black, 5)],
        );

        // Activate Aphelia's {4}{B} ability in PrecombatMain.
        let aphelia_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: aphelia_id,
                ability: aphelia_ab,
                payment: Some(mana_payment(&[(ManaType::Black, 5)])),
            },
        );
        game = pass_both_until_empty_stack(game);

        // Advance to DeclareAttackers and attack Bob with both 1/1 Snakes.
        for _ in 0..20 {
            if let Some(d) = game.pending_decision() {
                if matches!(d.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                    let did = d.id();
                    let s1 = oid(&game, CardId(2));
                    let s2 = oid(&game, CardId(3));
                    game = advance(
                        game,
                        ALICE,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareAttackers(vec![
                                AttackDeclaration {
                                    attacker: s1,
                                    defender: BOB,
                                    defending_planeswalker: None,
                                },
                                AttackDeclaration {
                                    attacker: s2,
                                    defender: BOB,
                                    defending_planeswalker: None,
                                },
                            ]),
                        },
                    );
                    continue;
                }
                if matches!(d.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))) {
                    let did = d.id();
                    game = advance(
                        game,
                        BOB,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareBlockers(vec![]),
                        },
                    );
                    continue;
                }
                break;
            }
            if game.turn().expect("turn").position().step == Step::PostcombatMain {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = advance(game, holder, GameCommand::Pass);
        }

        // Bob took 2 combat damage (20 -> 18) + ONE batched half-life loss (18 - 9 = 9), NOT two (9 - 5 = 4)!
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(9)),
            "Aphelia's delayed trigger must batch 2 Snakes into ONE half-life-loss trigger (18 -> 9, not 4)"
        );
    });
}

#[test]
fn reverify_eluge_aetherstorm_roc_bulwark_ox_and_syr_konrad_live() {
    with_large_stack(|| {
        let vocab = test_vocab();

        // 1. Eluge, the Shoreless Sea: ETB puts flood counter on Mountain -> becomes Island -> Eluge is 1/1 without stack overflow.
        let eluge = compile_card(
            &vocab,
            "Eluge, the Shoreless Sea",
            "Legendary Creature \u{2014} Elemental Fish",
            Some("{1}{U}{U}{U}"),
            Some(("*", "*")),
            "Eluge's power and toughness are each equal to the number of Islands you control.\nWhenever Eluge enters or attacks, put a flood counter on target land. It's an Island in addition to its other types for as long as it has a flood counter on it.\nThe first instant or sorcery spell you cast each turn costs {U} (or {1}) less to cast for each land you control with a flood counter on it.",
        );
        let mountain = compile_card(
            &vocab,
            "Mountain",
            "Basic Land \u{2014} Mountain",
            None,
            None,
            "({T}: Add {R}.)",
        );
        let mut g1 = start_game(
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
                    program: eluge,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: mountain,
                },
            ],
            &[(ALICE, ManaType::Blue, 4)],
        );
        let eluge_id = oid(&g1, CardId(1));
        g1 = advance(
            g1,
            ALICE,
            GameCommand::CastUntargeted {
                spell: eluge_id,
                payment: Some(mana_payment(&[(ManaType::Blue, 4)])),
            },
        );
        g1 = pass_both_until_empty_stack(g1);
        if let Some(d) = g1.pending_decision() {
            let did = d.id();
            let mtn_id = oid(&g1, CardId(2));
            g1 = advance(
                g1,
                ALICE,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(mtn_id)),
                },
            );
        }
        g1 = pass_both_until_empty_stack(g1);
        assert_eq!(
            g1.execution()
                .permanent_counter_count(oid(&g1, CardId(2)), CounterKind::Flood),
            RulesInteger::from(1),
            "Eluge must put a flood counter on Mountain without stack overflow"
        );
        let eval1 = g1.execution().evaluated_characteristics().expect("eval");
        let eluge_pt = &eval1
            .get(oid(&g1, CardId(1)))
            .expect("eluge")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived;
        assert_eq!(
            (eluge_pt.power.clone(), eluge_pt.toughness.clone()),
            (1.into(), 1.into()),
            "Eluge CDA must see the flooded Mountain as an Island (1/1)"
        );

        // 2. Aetherstorm Roc: ETB AnyOf energy trigger resolves cleanly without stack overflow.
        let roc = compile_card(
            &vocab,
            "Aetherstorm Roc",
            "Creature \u{2014} Bird",
            Some("{2}{W}{W}"),
            Some(("3", "3")),
            "Flying\nWhenever this creature or another creature you control enters, you get {E} (an energy counter).\nWhenever this creature attacks, you may pay {E}{E}. If you do, put a +1/+1 counter on it and tap up to one target creature defending player controls.",
        );
        let mut g2 = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: roc,
            }],
            &[(ALICE, ManaType::White, 4)],
        );
        let roc_id = oid(&g2, CardId(10));
        g2 = advance(
            g2,
            ALICE,
            GameCommand::CastUntargeted {
                spell: roc_id,
                payment: Some(mana_payment(&[(ManaType::White, 4)])),
            },
        );
        g2 = pass_both_until_empty_stack(g2);
        assert_eq!(
            g2.execution()
                .player_counters_of_kind(ALICE, CounterKind::Energy),
            RulesInteger::from(1),
            "Aetherstorm Roc ETB trigger must grant 1 energy without stack overflow"
        );

        // 3. Bulwark Ox: attacks while saddled -> sacrificed in response -> trigger STILL resolves!
        let ox = compile_card(
            &vocab,
            "Bulwark Ox",
            "Creature \u{2014} Ox Mount",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Whenever this creature attacks while saddled, put a +1/+1 counter on target creature.\nSacrifice this creature: Creatures you control with counters on them gain hexproof and indestructible until end of turn.\nSaddle 1 (Tap any number of other creatures you control with total power 1 or more: This Mount becomes saddled until end of turn. Saddle only as a sorcery.)",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let sac_ab = ox
            .activated
            .iter()
            .find(|a| a.source_cost.sacrifices_source())
            .expect("sac ability")
            .id;
        let saddle_ab = ox
            .activated
            .iter()
            .find(|a| a.source_cost.power_cost().is_some())
            .expect("saddle ability")
            .id;
        let mut g3 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(20),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: ox,
                },
                SeedCard {
                    card: CardId(21),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
            ],
            &[],
        );
        // Saddle Bulwark Ox using Grizzly Bears, then advance to DeclareAttackers and attack with Ox.
        let bear_id = oid(&g3, CardId(21));
        let ox_saddle_id = oid(&g3, CardId(20));
        g3 = advance(
            g3,
            ALICE,
            GameCommand::ActivateWithCreatures {
                source: ox_saddle_id,
                ability: saddle_ab,
                creatures: vec![bear_id],
            },
        );
        g3 = pass_both_until_empty_stack(g3);
        // Advance into DeclareAttackers
        for _ in 0..10 {
            if g3.pending_decision().is_some() {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                g3.execution().window().phase()
            else {
                break;
            };
            g3 = advance(g3, holder, GameCommand::Pass);
        }
        let d_atk = g3.pending_decision().expect("declare attackers");
        let did = d_atk.id();
        let ox_id = oid(&g3, CardId(20));
        g3 = advance(
            g3,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: ox_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        // Target Grizzly Bears with Bulwark Ox's trigger, then sacrifice Bulwark Ox in response!
        let d_tgt = g3.pending_decision().expect("trigger target");
        let did_tgt = d_tgt.id();
        g3 = advance(
            g3,
            ALICE,
            GameCommand::Reply {
                decision: did_tgt,
                choice: DecisionReply::TriggerTarget(TargetRef::Object(bear_id)),
            },
        );
        g3 = advance(
            g3,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: ox_id,
                ability: sac_ab,
                payment: None,
            },
        );
        g3 = pass_both_until_empty_stack(g3);
        assert_eq!(
            g3.execution()
                .permanent_counter_count(oid(&g3, CardId(21)), CounterKind::PlusOne),
            RulesInteger::from(1),
            "Bulwark Ox's attacks-while-saddled trigger must STILL resolve after Ox is sacrificed"
        );
    });
}

#[test]
fn silent_demotion_tier2_audit_lava_coil_phantom_nomad_village_rites_and_final_flourish() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let lava_coil = compile_card(
            &vocab,
            "Lava Coil",
            "Sorcery",
            Some("{1}{R}"),
            None,
            "Lava Coil deals 4 damage to target creature. If that creature would die this turn, exile it instead.",
        );
        let phantom_nomad = compile_card(
            &vocab,
            "Phantom Nomad",
            "Creature \u{2014} Spirit Nomad",
            Some("{1}{W}"),
            Some(("0", "0")),
            "This creature enters with two +1/+1 counters on it.\nIf damage would be dealt to this creature, prevent that damage. Remove a +1/+1 counter from this creature.",
        );
        let village_rites = compile_card(
            &vocab,
            "Village Rites",
            "Instant",
            Some("{B}"),
            None,
            "As an additional cost to cast this spell, sacrifice a creature.\nDraw two cards.",
        );
        let final_flourish = compile_card(
            &vocab,
            "Final Flourish",
            "Instant",
            Some("{1}{B}"),
            None,
            "Kicker\u{2014}Sacrifice an artifact or creature. (You may sacrifice an artifact or creature in addition to any other costs as you cast this spell.)\nTarget creature gets -2/-2 until end of turn. If this spell was kicked, that creature gets -6/-6 until end of turn instead.",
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
                    program: lava_coil,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: phantom_nomad,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: village_rites,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(6),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: final_flourish,
                },
                SeedCard {
                    card: CardId(7),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
            ],
            &[
                (ALICE, ManaType::Red, 2),
                (ALICE, ManaType::White, 2),
                (ALICE, ManaType::Black, 3),
            ],
        );

        // 1. Lava Coil deals 4 damage to Bob's Grizzly Bears -> exiles instead of dying.
        let bob_bear = oid(&game, CardId(2));
        let lava_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: lava_id,
                target: TargetRef::Object(bob_bear),
                payment: mana_payment(&[(ManaType::Red, 2)]),
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Exile,
            "Lava Coil must exile the killed creature instead of sending it to graveyard"
        );

        // 2. Phantom Nomad enters with two +1/+1 counters.
        let nomad_hand_id = oid(&game, CardId(3));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: nomad_hand_id,
                payment: Some(mana_payment(&[(ManaType::White, 2)])),
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(
            game.execution()
                .permanent_counter_count(oid(&game, CardId(3)), CounterKind::PlusOne),
            RulesInteger::from(2),
            "Phantom Nomad must enter with two +1/+1 counters"
        );

        // 3. Village Rites rejects casting without sacrificing a creature, then succeeds with sacrifice.
        let rites_id = oid(&game, CardId(4));
        assert!(
            try_advance(
                &game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: rites_id,
                    payment: Some(mana_payment(&[(ManaType::Black, 1)])),
                },
            )
            .is_err(),
            "Village Rites must enforce its mandatory creature sacrifice cost"
        );
        let hand_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();
        let alice_bear = oid(&game, CardId(5));
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: rites_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Black, 1)])),
                    objects: vec![CastResource::SacrificeForSpell(alice_bear)],
                    ..Default::default()
                },
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(obj(&game, CardId(5)).zone(), ObjectZone::Graveyard(ALICE));
        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after,
            hand_before + 1,
            "Village Rites (-1 cast, +2 drawn) must net +1 card in hand"
        );

        // 4. Final Flourish kicked by sacrificing Phantom Nomad gives Bob's second bear -6/-6 and kills it.
        let nomad_id = oid(&game, CardId(3));
        let bob_bear2 = oid(&game, CardId(7));
        let mut kicked = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Black, 2)])),
            objects: vec![CastResource::ExtraCost(nomad_id)],
            ..Default::default()
        };
        kicked.additional.insert(0, 1.into());
        let flourish_id = oid(&game, CardId(6));
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: flourish_id,
                target: Some(TargetRef::Object(bob_bear2)),
                payment: kicked,
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Graveyard(ALICE));
        assert_eq!(obj(&game, CardId(7)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn syr_konrad_the_grim_live_all_three_trigger_modes() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let konrad = compile_card(
            &vocab,
            "Syr Konrad, the Grim",
            "Legendary Creature \u{2014} Human Knight",
            Some("{3}{B}{B}"),
            Some(("5", "4")),
            "Whenever another creature dies, or a creature card is put into a graveyard from anywhere other than the battlefield, or a creature card leaves your graveyard, Syr Konrad deals 1 damage to each opponent.\n{1}{B}: Each player mills a card.",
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
        let exile_gy = compile_card(
            &vocab,
            "Cremate Test",
            "Instant",
            Some("{B}"),
            None,
            "Exile target card from a graveyard.",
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
                    program: konrad,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: bear,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(6),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: exile_gy.clone(),
                },
                SeedCard {
                    card: CardId(7),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: exile_gy,
                },
            ],
            &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Black, 2)],
        );

        // 1. Another creature dying triggers Syr Konrad -> Bob loses 1 life (20 -> 19).
        let bob_bear = oid(&game, CardId(2));
        let bolt_id = oid(&game, CardId(5));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Object(bob_bear),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(game.execution().life_total(BOB), Some(&19.into()));

        // 2. Creature leaving ALICE's graveyard triggers Syr Konrad -> Bob loses 1 life (19 -> 18).
        let alice_gy_bear = oid(&game, CardId(3));
        let ex1 = oid(&game, CardId(6));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: ex1,
                target: TargetRef::Object(alice_gy_bear),
                payment: mana_payment(&[(ManaType::Black, 1)]),
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(game.execution().life_total(BOB), Some(&18.into()));

        // 3. Creature leaving BOB's graveyard MUST NOT trigger Syr Konrad ("leaves your graveyard") -> stays 18!
        let bob_gy_bear = oid(&game, CardId(4));
        let ex2 = oid(&game, CardId(7));
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: ex2,
                target: TargetRef::Object(bob_gy_bear),
                payment: mana_payment(&[(ManaType::Black, 1)]),
            },
        );
        game = pass_both_until_empty_stack(game);
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&18.into()),
            "Syr Konrad must NOT trigger when a creature card leaves an opponent's graveyard"
        );
    });
}

#[test]
fn phyrexian_revoker_blocks_named_mana_ability() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let revoker = compile_card(
            &vocab,
            "Phyrexian Revoker",
            "Artifact Creature \u{2014} Phyrexian Horror",
            Some("{2}"),
            Some(("2", "1")),
            "As this creature enters, choose a nonland card name.\nActivated abilities of sources with the chosen name can't be activated.",
        );
        let elves = compile_card(
            &vocab,
            "Llanowar Elves",
            "Creature \u{2014} Elf Druid",
            Some("{G}"),
            Some(("1", "1")),
            "{T}: Add {G}.",
        );
        let mana_ab = elves.mana[0].id;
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
                    program: revoker,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: elves,
                },
            ],
            &[(ALICE, ManaType::Colourless, 2)],
        );

        let revoker_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: revoker_id,
                payment: Some(mana_payment(&[(ManaType::Colourless, 2)])),
            },
        );
        game = pass_both_until_empty_stack(game);
        let d = game
            .pending_decision()
            .expect("Phyrexian Revoker must prompt for a nonland card name");
        let did = d.id();
        let choice = match d.frame() {
            RuleFrame::EntryChoice(frame) => {
                let idx = frame
                    .card_names()
                    .iter()
                    .position(|n| n.as_str() == "Llanowar Elves")
                    .expect("Llanowar Elves in entry card names");
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::CardName(
                    spellwake_engine::land::CardNameIndex(idx),
                ))
            }
            RuleFrame::PromptChoice(f)
                if matches!(f.domain, ResolvedPromptDomain::CardName { .. }) =>
            {
                DecisionReply::PromptChoice(PromptChoiceReply::CardName(
                    "Llanowar Elves".to_owned(),
                ))
            }
            other => panic!("unexpected Phyrexian Revoker decision: {other:?}"),
        };
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice,
            },
        );
        // Pass to Bob and verify Llanowar Elves' mana ability is locked out!
        game = advance(game, ALICE, GameCommand::Pass);
        let err = try_advance(
            &game,
            BOB,
            GameCommand::ActivateMana {
                source: oid(&game, CardId(2)),
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_ab),
            },
        );
        assert!(
            err.is_err(),
            "Phyrexian Revoker naming Llanowar Elves must block its mana ability"
        );
    });
}

#[test]
fn tier1_silent_demotion_keywords_infect_exalted_and_bloodthirst() {
    with_large_stack(|| {
        let vocab = test_vocab();
        // 1. Glistener Elf (Infect) + Akrasan Squire (Exalted): attacking alone deals 2 poison counters, not life loss.
        let elf = compile_card(
            &vocab,
            "Glistener Elf",
            "Creature \u{2014} Phyrexian Elf Warrior",
            Some("{G}"),
            Some(("1", "1")),
            "Infect (This creature deals damage to creatures in the form of -1/-1 counters and to players in the form of poison counters.)",
        );
        let squire = compile_card(
            &vocab,
            "Akrasan Squire",
            "Creature \u{2014} Human Soldier",
            Some("{W}"),
            Some(("1", "1")),
            "Exalted (Whenever a creature you control attacks alone, that creature gets +1/+1 until end of turn.)",
        );
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::BeginningCombat,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: elf,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: squire,
                },
            ],
            &[],
        );

        let elf_id = oid(&game, CardId(1));
        for _ in 0..20 {
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                match d.frame() {
                    RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                                    attacker: elf_id,
                                    defender: BOB,
                                    defending_planeswalker: None,
                                }]),
                            },
                        );
                    }
                    RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::DeclareBlockers(vec![]),
                            },
                        );
                    }
                    other => panic!("unexpected combat decision: {other:?}"),
                }
                continue;
            }
            if game.turn().expect("turn").position().step == Step::PostcombatMain {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = advance(game, holder, GameCommand::Pass);
        }
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&20.into()),
            "Infect combat damage must NOT reduce Bob's life total"
        );
        assert_eq!(
            game.execution()
                .player_counters_of_kind(BOB, CounterKind::Poison),
            RulesInteger::from(2),
            "Glistener Elf (1/1) + Exalted (+1/+1) must deal 2 poison counters to Bob"
        );

        // 2. Bloodthirst 2: enters with two +1/+1 counters after an opponent was dealt damage this turn.
        let berserker = compile_card(
            &vocab,
            "Stormblood Berserker",
            "Creature \u{2014} Human Berserker",
            Some("{1}{R}"),
            Some(("1", "1")),
            "Bloodthirst 2 (If an opponent was dealt damage this turn, this creature enters with two +1/+1 counters on it.)\nMenace",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let mut g2 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(10),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(11),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: berserker,
                },
            ],
            &[(ALICE, ManaType::Red, 3)],
        );
        let bolt_id = oid(&g2, CardId(10));
        g2 = advance(
            g2,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        g2 = pass_both_until_empty_stack(g2);
        let berserker_id = oid(&g2, CardId(11));
        g2 = advance(
            g2,
            ALICE,
            GameCommand::CastUntargeted {
                spell: berserker_id,
                payment: Some(mana_payment(&[(ManaType::Red, 2)])),
            },
        );
        g2 = pass_both_until_empty_stack(g2);
        assert_eq!(
            g2.execution()
                .permanent_counter_count(oid(&g2, CardId(11)), CounterKind::PlusOne),
            RulesInteger::from(2),
            "Stormblood Berserker must enter with 2 +1/+1 counters via Bloodthirst 2"
        );
    });
}

#[test]
fn as_enters_body_transfers_chosen_card_type_color_and_aborts_empty_optional_sequence() {
    with_large_stack(|| {
        let vocab = test_vocab();

        // 1. Accepting OptionalSequence ("Yes") and choosing 0 objects on an "up to one" ZoneOp
        //    MUST abort the "If you do" +1/+1 counter placement (0 counters, not 1)!
        let sphinx = compile_card(
            &vocab,
            "Rescuer Sphinx Test",
            "Creature \u{2014} Sphinx",
            Some("{2}{U}"),
            Some(("3", "2")),
            "Flying\nAs this creature enters, you may return up to one nonland permanent you control to its owner's hand. If you do, this creature enters with a +1/+1 counter on it.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mut g1 = start_game(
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
                    program: sphinx,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Blue, 3)],
        );
        let sphinx_id = oid(&g1, CardId(1));
        g1 = advance(
            g1,
            ALICE,
            GameCommand::CastUntargeted {
                spell: sphinx_id,
                payment: Some(mana_payment(&[(ManaType::Blue, 3)])),
            },
        );
        g1 = pass_both_until_empty_stack(g1);
        let mut saw_objects_prompt = false;
        while let Some(d) = g1.pending_decision() {
            let did = d.id();
            let chooser = d.chooser();
            let choice = match d.frame() {
                RuleFrame::PromptChoice(f) => match &f.domain {
                    ResolvedPromptDomain::Options { .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0]))
                    }
                    ResolvedPromptDomain::Objects { .. } => {
                        saw_objects_prompt = true;
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![]))
                    }
                    other => panic!("unexpected Rescuer Sphinx domain: {other:?}"),
                },
                other => panic!("unexpected Rescuer Sphinx frame: {other:?}"),
            };
            g1 = advance(
                g1,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice,
                },
            );
        }
        assert!(
            saw_objects_prompt,
            "must reach the Objects prompt after accepting OptionalSequence"
        );
        assert_eq!(obj(&g1, CardId(1)).zone(), ObjectZone::Battlefield);
        assert_eq!(
            obj(&g1, CardId(2)).zone(),
            ObjectZone::Battlefield,
            "Choosing 0 objects to bounce must keep Grizzly Bears on the battlefield"
        );
        assert_eq!(
            g1.execution()
                .permanent_counter_count(oid(&g1, CardId(1)), CounterKind::PlusOne),
            RulesInteger::from(0),
            "OptionalSequence with 0 bounced objects must abort the 'If you do' +1/+1 counter"
        );

        // 2. Chosen card type via as_enters_body must transfer from stack ObjectId to battlefield
        //    ObjectId (e.g., taxing spells of the chosen card type by {1}).
        let chosen_type_tax = compile_card(
            &vocab,
            "Type Tax Relic",
            "Artifact",
            Some("{2}"),
            None,
            "As this artifact enters, look at an opponent's hand, then choose a card type.\nSpells of the chosen type cost {1} more to cast.",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let mut g2 = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(10),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: chosen_type_tax,
                },
                SeedCard {
                    card: CardId(11),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            &[(ALICE, ManaType::Colourless, 2), (ALICE, ManaType::Red, 1)],
        );
        let tax_id = oid(&g2, CardId(10));
        g2 = advance(
            g2,
            ALICE,
            GameCommand::CastUntargeted {
                spell: tax_id,
                payment: Some(mana_payment(&[(ManaType::Colourless, 2)])),
            },
        );
        g2 = pass_both_until_empty_stack(g2);
        let mut saw_card_type_prompt = false;
        while let Some(d2) = g2.pending_decision() {
            let did2 = d2.id();
            let chooser = d2.chooser();
            let choice = match d2.frame() {
                RuleFrame::PromptChoice(f) => match &f.domain {
                    ResolvedPromptDomain::Players { candidates, .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![candidates[0]]))
                    }
                    ResolvedPromptDomain::CardType { .. } => {
                        saw_card_type_prompt = true;
                        DecisionReply::PromptChoice(PromptChoiceReply::CardType(
                            spellwake_engine::characteristics::CardType::Instant,
                        ))
                    }
                    other => panic!("unexpected Type Tax Relic domain: {other:?}"),
                },
                other => panic!("unexpected Type Tax Relic frame: {other:?}"),
            };
            g2 = advance(
                g2,
                chooser,
                GameCommand::Reply {
                    decision: did2,
                    choice,
                },
            );
        }
        assert!(
            saw_card_type_prompt,
            "Type Tax Relic must prompt for CardType via as_enters_body"
        );
        assert_eq!(obj(&g2, CardId(10)).zone(), ObjectZone::Battlefield);
        // Lightning Bolt (Instant) must now cost {1}{R}, so paying only {R} must fail!
        let underpaid_bolt = try_advance(
            &g2,
            ALICE,
            GameCommand::CastPaid {
                spell: oid(&g2, CardId(11)),
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        assert!(
            underpaid_bolt.is_err(),
            "entry_chosen_card_types must transfer to battlefield permanent so Instant spells are taxed by {{1}}"
        );

        // 3. Chosen color via as_enters_body must transfer into self.entry_color_choices on the
        //    entering permanent so mana abilities of the chosen color work cleanly!
        let heart = compile_card(
            &vocab,
            "Color Choice Relic",
            "Artifact",
            Some("{2}"),
            None,
            "As this artifact enters, look at an opponent's hand, then choose a color.\n{T}: Add one mana of the chosen color.",
        );
        let heart_ab = heart.mana[0].id;
        let mut g3 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: heart,
            }],
            &[(ALICE, ManaType::Colourless, 2)],
        );
        let heart_id = oid(&g3, CardId(20));
        g3 = advance(
            g3,
            ALICE,
            GameCommand::CastUntargeted {
                spell: heart_id,
                payment: Some(mana_payment(&[(ManaType::Colourless, 2)])),
            },
        );
        g3 = pass_both_until_empty_stack(g3);
        let mut saw_color_prompt = false;
        while let Some(d3) = g3.pending_decision() {
            let did3 = d3.id();
            let chooser = d3.chooser();
            let choice = match d3.frame() {
                RuleFrame::PromptChoice(f) => match &f.domain {
                    ResolvedPromptDomain::Players { candidates, .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![candidates[0]]))
                    }
                    ResolvedPromptDomain::Color { .. } => {
                        saw_color_prompt = true;
                        DecisionReply::PromptChoice(PromptChoiceReply::Color(ManaType::Red))
                    }
                    other => panic!("unexpected Color Choice Relic domain: {other:?}"),
                },
                other => panic!("unexpected Color Choice Relic frame: {other:?}"),
            };
            g3 = advance(
                g3,
                chooser,
                GameCommand::Reply {
                    decision: did3,
                    choice,
                },
            );
        }
        assert!(
            saw_color_prompt,
            "Color Choice Relic must prompt for Color via as_enters_body"
        );
        assert_eq!(obj(&g3, CardId(20)).zone(), ObjectZone::Battlefield);
        let heart_bf = oid(&g3, CardId(20));
        g3 = advance(
            g3,
            ALICE,
            GameCommand::ActivateMana {
                source: heart_bf,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(heart_ab),
            },
        );
        assert_eq!(
            g3.execution().mana(ALICE, ManaType::Red),
            RulesInteger::from(1),
            "as_enters_body chosen color must transfer into entry_color_choices so {{T}} adds {{R}}"
        );
    });
}
