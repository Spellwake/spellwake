//! Live `GameState` E2E regression suite for Wave 3 systemic semantic fixes across
//! `oracle_compiler`, `card_programs`, and `engine`:
//!
//! - `Goldspan Dragon` (`TriggerEvent::AnyOf` containing `Targeted` fires on spell target)
//! - `Crowded Crypt` (post-cost `departed_source_counters` LKI on sacrificed artifact)
//! - `Murder Investigation` & `Fruit of the First Tree` (`AttachedHost` LKI on host death)
//! - `Lochmere Serpent` (activated ability `graveyard_target_bounds` multi-target graveyard exile)
//! - `Carom` (`RedirectNextDamage` `bound_target` on two-target spell)
//! - `Glen Elendra's Answer` (`StackOpKind::Counter` populates `last_action_lki`)
//! - `Voice of Resurgence` (`during your turn` preserved on `AnyOf([SpellCast, Dies])`)
//! - `Homeward Path` (multi-player `ControlOp::Gain` partitions by object owner)
//! - `Kemba, Kha Enduring` (`attach_equipment_to_*` attaches to entering Cat, not self)
//! - `Zurgo Helmsmasher` (`Dies { mode: DamagedBySource }` uses `EachOccurrence` per CR 603.2c)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatRules},
    damage::DamageRecipient,
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear",
        "Cat",
        "Cleric",
        "Dragon",
        "Elemental",
        "Faerie",
        "Human",
        "Noble",
        "Orc",
        "Serpent",
        "Soldier",
        "Spirit",
        "Warrior",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave3".into(), [43u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000044".to_string()),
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
        program_evidence: "systemic-semantic-wave3",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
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
        "systemic-semantic-wave3".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "systemic-semantic-wave3-v1".into(),
        "systemic-semantic-wave3".into(),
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
        GameId(9600),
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
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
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

#[track_caller]
fn advance(game: GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("advance failed for {actor:?}: {e:?}"))
    .into_state()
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

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(seat))
        .count()
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .expect("seat life")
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
            if let RuleFrame::Triggers(order) = d.frame() {
                let did = d.id();
                let chooser = order.chooser();
                let ids = order.instances().to_vec();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::OrderTriggers(ids),
                    },
                );
                continue;
            }
            if let RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(f)) =
                d.frame()
            {
                let did = d.id();
                let chooser = f.chooser();
                let order = f.domain().to_vec();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::OrderGraveyard(order),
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
    for _ in 0..120 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.turn().expect("turn").position().step == target_step
            && game.execution().window().entries().is_empty()
        {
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

fn grizzly_bears(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    )
}

fn shock(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    )
}

fn lightning_bolt(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    )
}

fn giant_growth(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Giant Growth",
        "Instant",
        Some("{G}"),
        None,
        "Target creature gets +3/+3 until end of turn.",
    )
}

#[test]
fn wave3_goldspan_dragon_anyof_targeted_creates_treasure() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let goldspan = compile_card(
            &vocab,
            "Goldspan Dragon",
            "Creature \u{2014} Dragon",
            Some("{3}{R}{R}"),
            Some(("4", "4")),
            "Flying, haste\nWhenever this creature attacks or becomes the target of a spell, create a Treasure token.\nTreasures you control have \"{T}, Sacrifice this artifact: Add two mana of any one color.\"",
        );

        let c_dragon = CardId(1);
        let c_growth = CardId(2);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_dragon,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: goldspan,
                },
                SeedCard {
                    card: c_growth,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: giant_growth(&vocab),
                },
            ],
            &[(ALICE, ManaType::Green, 1)],
        );

        let dragon_oid = oid(&game, c_dragon);
        let growth_oid = oid(&game, c_growth);
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: growth_oid,
                target: TargetRef::Object(dragon_oid),
                payment: mana_payment(&[(ManaType::Green, 1)]),
            },
        );
        game = resolve_stack(game);

        let tokens = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .count();
        assert_eq!(
            tokens, 1,
            "targeting Goldspan Dragon with Giant Growth MUST trigger AnyOf(Targeted) and create 1 Treasure token"
        );
    });
}

#[test]
fn wave3_crowded_crypt_sacrificed_source_counters_lki() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let crypt = compile_card(
            &vocab,
            "Crowded Crypt",
            "Artifact",
            Some("{2}{B}"),
            None,
            "{T}: Add {B}.\nWhenever a creature you control dies, put a corpse counter on this artifact.\n{4}{B}{B}, {T}, Sacrifice this artifact: Create a 2/2 black Zombie creature token with decayed for each corpse counter on this artifact. (A creature with decayed can't block. When it attacks, sacrifice it at end of combat.)",
        );
        let sac_ab = crypt
            .activated
            .iter()
            .find(|a| a.mana_cost != ManaCost::free())
            .expect("Crowded Crypt sacrifice ability")
            .id;

        let c_crypt = CardId(10);
        let corpse = CounterKind::from_oracle_label("corpse").expect("corpse counter");
        let mut game = start_game_with_setup(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: c_crypt,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crypt,
            }],
            &[(ALICE, ManaType::Black, 6)],
            |g| {
                let id = oid(g, c_crypt);
                g.seed_permanent_counter(id, corpse, 3.into())
            },
        );

        let crypt_oid = oid(&game, c_crypt);
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: crypt_oid,
                ability: sac_ab,
                payment: Some(mana_payment(&[(ManaType::Black, 6)])),
            },
        );
        game = resolve_stack(game);

        let zombies = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .count();
        assert_eq!(
            zombies, 3,
            "sacrificing Crowded Crypt with 3 corpse counters must create 3 Zombie tokens via departed_source_counters LKI"
        );
    });
}

#[test]
fn wave3_murder_investigation_and_fruit_of_first_tree_host_dies_lki() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let murder_inv = compile_card(
            &vocab,
            "Murder Investigation",
            "Enchantment \u{2014} Aura",
            Some("{1}{W}"),
            None,
            "Enchant creature you control\nWhen enchanted creature dies, create X 1/1 white Soldier creature tokens, where X is its power.",
        );
        let fruit = compile_card(
            &vocab,
            "Fruit of the First Tree",
            "Enchantment \u{2014} Aura",
            Some("{3}{G}"),
            None,
            "Enchant creature\nWhen enchanted creature dies, you gain X life and draw X cards, where X is its toughness.",
        );
        let fatty = compile_card(
            &vocab,
            "Hill Bear",
            "Creature \u{2014} Bear",
            Some("{2}{G}"),
            Some(("4", "3")),
            "",
        );

        let c_host = CardId(20);
        let c_inv = CardId(21);
        let c_fruit = CardId(22);
        let c_bolt = CardId(23);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_host,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: fatty,
                },
                SeedCard {
                    card: c_inv,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: murder_inv,
                },
                SeedCard {
                    card: c_fruit,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: fruit,
                },
                SeedCard {
                    card: c_bolt,
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: lightning_bolt(&vocab),
                },
            ],
            &[
                (ALICE, ManaType::White, 2),
                (ALICE, ManaType::Green, 4),
                (BOB, ManaType::Red, 1),
            ],
        );

        let host_oid = oid(&game, c_host);
        let inv_oid = oid(&game, c_inv);
        let fruit_oid = oid(&game, c_fruit);
        let bolt_oid = oid(&game, c_bolt);

        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: inv_oid,
                target: TargetRef::Object(host_oid),
                payment: mana_payment(&[(ManaType::White, 2)]),
            },
        );
        game = resolve_stack(game);
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: fruit_oid,
                target: TargetRef::Object(host_oid),
                payment: mana_payment(&[(ManaType::Green, 4)]),
            },
        );
        game = resolve_stack(game);

        let alice_hand_before = hand_count(&game, ALICE);
        // Bob bolts Alice's 4/3 creature -> dies -> both Aura triggers fire using LKI power 4 and toughness 3!
        game = advance(game, ALICE, GameCommand::Pass);
        game = advance(
            game,
            BOB,
            GameCommand::CastPaid {
                spell: bolt_oid,
                target: TargetRef::Object(host_oid),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_stack(game);

        let soldiers = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .count();
        assert_eq!(
            soldiers, 4,
            "Murder Investigation must create 4 Soldier tokens equal to dead host's LKI power"
        );
        assert_eq!(
            life_of(&game, ALICE),
            RulesInteger::from(23),
            "Fruit of the First Tree must gain 3 life equal to dead host's LKI toughness"
        );
        assert_eq!(
            hand_count(&game, ALICE),
            alice_hand_before + 3,
            "Fruit of the First Tree must draw 3 cards equal to dead host's LKI toughness"
        );
    });
}

#[test]
fn wave3_lochmere_serpent_graveyard_multi_target_activation() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let serpent = compile_card(
            &vocab,
            "Lochmere Serpent",
            "Creature \u{2014} Serpent",
            Some("{4}{U}{B}"),
            Some(("7", "7")),
            "Flash\n{U}, Sacrifice an Island: This creature can't be blocked this turn.\n{B}, Sacrifice a Swamp: You gain 1 life and draw a card.\n{U}{B}: Exile five target cards from an opponent's graveyard. Return this card from your graveyard to your hand. Activate only as a sorcery.",
        );
        let gy_ab = serpent
            .activated
            .last()
            .expect("Lochmere Serpent graveyard ability")
            .id;

        let c_serpent = CardId(30);
        let mut cards = vec![SeedCard {
            card: c_serpent,
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: serpent,
        }];
        let mut gy_cards = Vec::new();
        for i in 0..5u64 {
            let cid = CardId(31 + i);
            gy_cards.push(cid);
            cards.push(SeedCard {
                card: cid,
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: grizzly_bears(&vocab),
            });
        }

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            cards,
            &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Black, 1)],
        );

        let serpent_oid = oid(&game, c_serpent);
        let targets: Vec<TargetRef> = gy_cards
            .iter()
            .map(|&cid| TargetRef::Object(oid(&game, cid)))
            .collect();

        game = advance(
            game,
            ALICE,
            GameCommand::ActivatePermanentTargets {
                source: serpent_oid,
                ability: gy_ab,
                targets,
                payment: Some(mana_payment(&[(ManaType::Blue, 1), (ManaType::Black, 1)])),
            },
        );
        game = resolve_stack(game);

        for cid in gy_cards {
            assert_eq!(
                obj(&game, cid).zone(),
                ObjectZone::Exile,
                "targeted opponent graveyard card must be exiled"
            );
        }
        assert_eq!(
            obj(&game, c_serpent).zone(),
            ObjectZone::Hand(ALICE),
            "Lochmere Serpent must return from graveyard to Alice's hand"
        );
    });
}

#[test]
fn wave3_carom_redirects_one_damage_between_two_targets() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let carom = compile_card(
            &vocab,
            "Carom",
            "Instant",
            Some("{1}{W}"),
            None,
            "The next 1 damage that would be dealt to target creature this turn is dealt to another target creature instead.\nDraw a card.",
        );

        let c_carom = CardId(40);
        let c_shock = CardId(41);
        let c_alice_bear = CardId(42);
        let c_bob_bear = CardId(43);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_carom,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: carom,
                },
                SeedCard {
                    card: c_shock,
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: shock(&vocab),
                },
                SeedCard {
                    card: c_alice_bear,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_bob_bear,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: grizzly_bears(&vocab),
                },
            ],
            &[(ALICE, ManaType::White, 2), (BOB, ManaType::Red, 1)],
        );

        let carom_oid = oid(&game, c_carom);
        let shock_oid = oid(&game, c_shock);
        let alice_bear_oid = oid(&game, c_alice_bear);
        let bob_bear_oid = oid(&game, c_bob_bear);

        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: carom_oid,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::White, 2)])),
                    permanent_targets: vec![
                        TargetRef::Object(alice_bear_oid),
                        TargetRef::Object(bob_bear_oid),
                    ],
                    ..CastingPayment::default()
                },
            },
        );
        game = resolve_stack(game);

        // Bob casts Shock (2 damage) on Alice's 2/2 Bear -> 1 redirected to Bob's Bear, 1 hits Alice's Bear -> both survive!
        game = advance(game, ALICE, GameCommand::Pass);
        game = advance(
            game,
            BOB,
            GameCommand::CastPaid {
                spell: shock_oid,
                target: TargetRef::Object(alice_bear_oid),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_stack(game);

        assert_eq!(
            obj(&game, c_alice_bear).zone(),
            ObjectZone::Battlefield,
            "Alice's 2/2 Bear must survive Shock because Carom redirected 1 damage"
        );
        assert_eq!(
            game.execution().battlefield_marked_damage(alice_bear_oid),
            Some(RulesInteger::from(1)),
            "Alice's Bear must take only 1 damage"
        );
        assert_eq!(
            game.execution().battlefield_marked_damage(bob_bear_oid),
            Some(RulesInteger::from(1)),
            "Bob's Bear must take the 1 redirected damage from Carom"
        );
    });
}

#[test]
fn wave3_glen_elendras_answer_creates_faerie_per_countered_spell() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let answer = compile_card(
            &vocab,
            "Glen Elendra's Answer",
            "Instant",
            Some("{2}{U}{U}"),
            None,
            "This spell can't be countered.\nCounter all spells your opponents control and all abilities your opponents control. Create a 1/1 blue and black Faerie creature token with flying for each spell and ability countered this way.",
        );

        let c_answer = CardId(50);
        let c_bear = CardId(51);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            BOB,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_answer,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: answer,
                },
                SeedCard {
                    card: c_bear,
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: grizzly_bears(&vocab),
                },
            ],
            &[(BOB, ManaType::Green, 2), (ALICE, ManaType::Blue, 4)],
        );

        let bear_oid = oid(&game, c_bear);
        let answer_oid = oid(&game, c_answer);
        game = advance(
            game,
            BOB,
            GameCommand::CastUntargeted {
                spell: bear_oid,
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        game = advance(game, BOB, GameCommand::Pass);
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: answer_oid,
                payment: Some(mana_payment(&[(ManaType::Blue, 4)])),
            },
        );
        game = resolve_stack(game);

        assert_eq!(
            obj(&game, c_bear).zone(),
            ObjectZone::Graveyard(BOB),
            "Bob's spell must be countered"
        );
        let faeries = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .count();
        assert_eq!(
            faeries, 1,
            "Glen Elendra's Answer must create 1 Faerie token for the countered opponent spell"
        );
    });
}

#[test]
fn wave3_voice_of_resurgence_only_triggers_during_your_turn() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let voice_prog = || {
            compile_card(
                &vocab,
                "Voice of Resurgence",
                "Creature \u{2014} Elemental",
                Some("{G}{W}"),
                Some(("2", "2")),
                "Whenever an opponent casts a spell during your turn and when this creature dies, create a green and white Elemental creature token with \"This token's power and toughness are each equal to the number of creatures you control.\"",
            )
        };

        // Case 1: Bob's turn -> Bob casts Shock targeting Alice -> Voice MUST NOT trigger!
        {
            let c_voice = CardId(60);
            let c_shock = CardId(61);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                BOB,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_voice,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: voice_prog(),
                    },
                    SeedCard {
                        card: c_shock,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: shock(&vocab),
                    },
                ],
                &[(BOB, ManaType::Red, 1)],
            );
            let shock_oid = oid(&game, c_shock);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: shock_oid,
                    target: TargetRef::Player(ALICE),
                    payment: mana_payment(&[(ManaType::Red, 1)]),
                },
            );
            game = resolve_stack(game);
            let tokens = game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
                .count();
            assert_eq!(
                tokens, 0,
                "Voice of Resurgence must NOT trigger when opponent casts a spell during opponent's own turn"
            );
        }

        // Case 2: Alice's turn -> Bob casts Shock targeting Alice -> Voice MUST trigger and create 1 Elemental!
        {
            let c_voice = CardId(62);
            let c_shock = CardId(63);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_voice,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: voice_prog(),
                    },
                    SeedCard {
                        card: c_shock,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: shock(&vocab),
                    },
                ],
                &[(BOB, ManaType::Red, 1)],
            );
            let shock_oid = oid(&game, c_shock);
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: shock_oid,
                    target: TargetRef::Player(ALICE),
                    payment: mana_payment(&[(ManaType::Red, 1)]),
                },
            );
            game = resolve_stack(game);
            let tokens = game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
                .count();
            assert_eq!(
                tokens, 1,
                "Voice of Resurgence MUST trigger when opponent casts a spell during Alice's turn"
            );
        }
    });
}

#[test]
fn wave3_homeward_path_returns_all_creatures_to_owners() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let path = compile_card(
            &vocab,
            "Homeward Path",
            "Land",
            None,
            None,
            "{T}: Add {C}.\n{T}: Each player gains control of all creatures they own.",
        );
        let control_ab = path
            .activated
            .last()
            .expect("Homeward Path control ability")
            .id;

        let c_path = CardId(70);
        let c_alice_bear = CardId(71);
        let c_bob_bear = CardId(72);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_path,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: path,
                },
                // Swapped controllers: Bob controls Alice's Bear, Alice controls Bob's Bear!
                SeedCard {
                    card: c_alice_bear,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_bob_bear,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: grizzly_bears(&vocab),
                },
            ],
            &[],
        );

        let path_oid = oid(&game, c_path);
        let alice_bear_oid = oid(&game, c_alice_bear);
        let bob_bear_oid = oid(&game, c_bob_bear);

        game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: path_oid,
                ability: control_ab,
                payment: None,
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval.get(alice_bear_oid).and_then(|c| c.controller),
            Some(ALICE),
            "Alice must regain control of the Bear she owns"
        );
        assert_eq!(
            eval.get(bob_bear_oid).and_then(|c| c.controller),
            Some(BOB),
            "Bob must regain control of the Bear he owns"
        );
    });
}

#[test]
fn wave3_kemba_attaches_equipment_to_entering_cat_not_self() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let kemba = compile_card(
            &vocab,
            "Kemba, Kha Enduring",
            "Legendary Creature \u{2014} Cat Cleric",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Whenever Kemba or another Cat you control enters, attach up to one target Equipment you control to that creature.\nEquipped creatures you control get +1/+1.\n{3}{W}{W}: Create a 2/2 white Cat creature token.",
        );
        let short_sword = compile_card(
            &vocab,
            "Short Sword",
            "Artifact \u{2014} Equipment",
            Some("{1}"),
            None,
            "Equipped creature gets +1/+1.\nEquip {1}",
        );
        let cat = compile_card(
            &vocab,
            "Savannah Lions",
            "Creature \u{2014} Cat",
            Some("{W}"),
            Some(("2", "1")),
            "",
        );

        let c_kemba = CardId(80);
        let c_sword = CardId(81);
        let c_cat = CardId(82);
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_kemba,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: kemba,
                },
                SeedCard {
                    card: c_sword,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: short_sword,
                },
                SeedCard {
                    card: c_cat,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: cat,
                },
            ],
            &[(ALICE, ManaType::White, 1)],
        );

        let sword_oid = oid(&game, c_sword);
        let cat_hand = oid(&game, c_cat);
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: cat_hand,
                payment: Some(mana_payment(&[(ManaType::White, 1)])),
            },
        );
        game = resolve_stack(game);

        // Kemba's ETB trigger prompts for up to one target Equipment -> select Short Sword!
        let d = game
            .pending_decision()
            .expect("Kemba trigger target decision");
        let did = d.id();
        let reply = match d.frame() {
            RuleFrame::TriggerTarget(tf) if tf.permanent_target_bounds().is_some() => {
                DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(sword_oid)])
            }
            RuleFrame::TriggerTarget(_) => {
                DecisionReply::TriggerTarget(TargetRef::Object(sword_oid))
            }
            other => panic!("unexpected Kemba decision: {other:?}"),
        };
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: reply,
            },
        );
        game = resolve_stack(game);

        let cat_bf = oid(&game, c_cat);
        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval.get(sword_oid).and_then(|c| c.attached_to),
            Some(TargetRef::Object(cat_bf)),
            "Kemba must attach Short Sword to the entering Cat, not to Short Sword itself"
        );
    });
}

#[test]
fn wave3_zurgo_helmsmasher_triggers_once_per_dying_blocker() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let zurgo = compile_card(
            &vocab,
            "Zurgo Helmsmasher",
            "Legendary Creature \u{2014} Orc Warrior",
            Some("{2}{R}{W}{B}"),
            Some(("7", "2")),
            "Haste\nZurgo attacks each combat if able.\nDuring your turn, Zurgo has indestructible.\nWhenever a creature dealt damage by Zurgo this turn dies, put a +1/+1 counter on Zurgo.",
        );

        let c_zurgo = CardId(90);
        let c_b1 = CardId(91);
        let c_b2 = CardId(92);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::DeclareAttackers,
            20,
            vec![
                SeedCard {
                    card: c_zurgo,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: zurgo,
                },
                SeedCard {
                    card: c_b1,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_b2,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: grizzly_bears(&vocab),
                },
            ],
            &[],
        );

        let zurgo_oid = oid(&game, c_zurgo);
        let b1_oid = oid(&game, c_b1);
        let b2_oid = oid(&game, c_b2);

        let d = game.pending_decision().expect("attackers");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: zurgo_oid,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = pass_until_decision_or_step(game, Step::DeclareBlockers);
        let d = game.pending_decision().expect("blockers");
        let did = d.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareBlockers(vec![
                    BlockDeclaration {
                        blocker: b1_oid,
                        attacker: zurgo_oid,
                    },
                    BlockDeclaration {
                        blocker: b2_oid,
                        attacker: zurgo_oid,
                    },
                ]),
            },
        );
        game = pass_until_decision_or_step(game, Step::CombatDamage);
        // Handle any DamageAssignments or blocker damage order decisions and advance through CombatDamage.
        for _ in 0..16 {
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                match d.frame() {
                    RuleFrame::Combat(
                        spellwake_engine::combat::CombatDecision::DamageAssignments(da),
                    ) => {
                        let chooser = da.chooser();
                        let assignments = if chooser == ALICE {
                            vec![
                                CombatDamageAssignment {
                                    source: zurgo_oid,
                                    target: DamageRecipient::Creature(b1_oid),
                                    amount: 4.into(),
                                },
                                CombatDamageAssignment {
                                    source: zurgo_oid,
                                    target: DamageRecipient::Creature(b2_oid),
                                    amount: 3.into(),
                                },
                            ]
                        } else {
                            vec![
                                CombatDamageAssignment {
                                    source: b1_oid,
                                    target: DamageRecipient::Creature(zurgo_oid),
                                    amount: 2.into(),
                                },
                                CombatDamageAssignment {
                                    source: b2_oid,
                                    target: DamageRecipient::Creature(zurgo_oid),
                                    amount: 2.into(),
                                },
                            ]
                        };
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::AssignCombatDamage(assignments),
                            },
                        );
                        continue;
                    }
                    RuleFrame::Triggers(order) => {
                        let chooser = order.chooser();
                        let ids = order.instances().to_vec();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::OrderTriggers(ids),
                            },
                        );
                        continue;
                    }
                    RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(
                        f,
                    )) => {
                        let chooser = f.chooser();
                        let order = f.domain().to_vec();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::OrderGraveyard(order),
                            },
                        );
                        continue;
                    }
                    _ => break,
                }
            }
            if obj(&game, c_b1).zone() == ObjectZone::Graveyard(BOB)
                && obj(&game, c_b2).zone() == ObjectZone::Graveyard(BOB)
            {
                break;
            }
            if game.turn().expect("turn").position().step == Step::PostcombatMain {
                break;
            }
            let h = holder(&game);
            game = advance(game, h, GameCommand::Pass);
        }
        game = resolve_stack(game);

        assert_eq!(obj(&game, c_b1).zone(), ObjectZone::Graveyard(BOB));
        assert_eq!(obj(&game, c_b2).zone(), ObjectZone::Graveyard(BOB));
        assert_eq!(
            game.execution()
                .counters_of_kind(zurgo_oid, CounterKind::PlusOne),
            RulesInteger::from(2),
            "Zurgo Helmsmasher must trigger once per dying creature (CR 603.2c) and receive 2 +1/+1 counters"
        );
    });
}
