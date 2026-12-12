//! Live `GameState` regression tests for Phase B3 systemic CR fixes discovered during Wave 2
//! `tier2_medium` `silent-demotion` live audits:
//! 1. `ManaValueFilter::CompareAnchor` in `spell_filter_matches_cast_with_source` (*As Foretold*).
//! 2. `CastPermissionRule::ZoneCastExt` `max_mv` + `"Once during each of your turns"`
//!    `own_turn_only` (*Arcade Gannon*).
//! 3. `StaticDamageRule::MinimumLifeTotal { floor }` only caps when life >= floor (*Ali from Cairo*).
//! 4. `StaticDrawRule::ModifyDraw { skip_first_draw_step }` keys off turn-based `DrawOrigin::Turn`
//!    rather than global turn draw ordinal (*Alhammarret's Archive*).
//! 5. `ObjectFilterFlags::SUSPECTED` honors LKI `ObjectCharacteristics::suspected` after sacrifice
//!    (*Agency Coroner*).
//! 6. `"if you cast it from anywhere other than your hand"` requires `WasCast` + not from hand,
//!    excluding tokens and reanimation (*Alex Wilder, Runaway*).
//! 7. `CastTimingRestriction::DuringDeclareAttackersIfAttacked` requires a creature attacking
//!    `caster` directly (not a planeswalker, not another player) (*Deep Wood*).
//! 8. `SourceStateExpr::EnteredFromZone(Graveyard)` honors `OpponentGraveyard` recorded in
//!    `entered_from_zone` instead of falling back to un-owned `entered_from_graveyard`
//!    (*Archfiend's Vessel*).
//! 9. `DealDamageSpec::exile_if_dies` (`ExileIfDiesMode`) distinguishes `TargetedCreature` /
//!    `TargetedPermanent` (exiles even if prevented: *Scorchmark*, *Flame-Blessed Bolt*) from
//!    `CreatureDealtDamage` (creature-only + positive damage dealt: *Pillar of Flame*).
//! 10. `ExtraActivationCost::DiscardCards { random: true }` draws from `GameState`'s `EntropyTape`
//!     without replacement (*Sonic Burst*).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Angel",
        "Bear",
        "Cleric",
        "Demon",
        "Detective",
        "Dog",
        "Elemental",
        "Human",
        "Scientist",
        "Scout",
        "Soldier",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage3-phase-b3-fixes".into(), [13u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000004".to_string()),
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
        program_evidence: "stage3-phase-b3-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn make_planeswalker(vocab: &CreatureTypeVocabulary, loyalty: i64) -> Program {
    let mut program = compile_card(vocab, "Test Walker", "Artifact", Some("{0}"), None, "Flash");
    program.card_types = BTreeSet::from([spellwake_engine::program::CardType::Planeswalker]);
    program.printed_loyalty = Some(loyalty.into());
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate planeswalker: {e:?}"));
    program
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for i in 0..8 {
        cards.push(SeedCard {
            card: CardId(1000 + i as u64),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
        cards.push(SeedCard {
            card: CardId(2000 + i as u64),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "stage3-phase-b3-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage3-phase-b3-fixes-v1".into(),
        "stage3-phase-b3-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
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
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(1), context, seed, TurnStart { number: 1, step })
        .expect("init game")
        .into_state()
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_at(vocab, ALICE, Step::PrecombatMain, 20, cards, mana)
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    try_advance(game, actor, command.clone())
        .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let mut g = game.clone();
    for _ in 0..2 {
        g = pass(&g);
    }
    g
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

fn pay_mana(items: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("life total")
        .clone()
}

fn pass_until_step(mut game: GameState, target_active: SeatId, target_step: Step) -> GameState {
    for _ in 0..40 {
        let pos = game.turn().expect("turn").position();
        if game.execution().window().active_player() == target_active
            && pos.step == target_step
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
            && game.execution().window().entries().is_empty()
        {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            panic!("unexpected pending decision while advancing: {pending:?}");
        }
        game = pass(&game);
    }
    panic!("did not reach ({target_active:?}, {target_step:?})");
}

// =========================================================================
// 1. ManaValueFilter::CompareAnchor in spell_filter_matches_cast (As Foretold)
// =========================================================================

#[test]
fn as_foretold_enforces_time_counter_mana_value_limit() {
    let vocab = test_vocab();
    let as_foretold = compile_card(
        &vocab,
        "As Foretold",
        "Enchantment",
        Some("{2}{U}"),
        None,
        "At the beginning of your upkeep, put a time counter on this enchantment.\nOnce each turn, you may pay {0} rather than pay the mana cost for a spell you cast with mana value X or less, where X is the number of time counters on this enchantment.",
    );
    let divination = compile_card(
        &vocab,
        "Divination",
        "Sorcery",
        Some("{2}{U}"),
        None,
        "Draw two cards.",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );

    let game = start_game_at(
        vocab,
        ALICE,
        Step::Untap,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: as_foretold,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: divination,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[],
    );

    // Upkeep trigger resolves to put 1 time counter on As Foretold, then advance to PrecombatMain.
    let game = pass_until_step(game, ALICE, Step::PrecombatMain);
    assert_eq!(
        game.execution().counters_of_kind(
            object(&game, 1).id(),
            spellwake_engine::effects::CounterKind::from_oracle_label("time")
                .expect("time counter"),
        ),
        1.into(),
        "As Foretold must have 1 time counter after Alice's upkeep"
    );

    let as_foretold_id = object(&game, 1).id();

    // MV 3 Divination MUST be rejected for {0} when As Foretold only has 1 time counter.
    let bad = try_advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                alternative_cost_source: Some(as_foretold_id),
                ..CastingPayment::default()
            },
        },
    );
    assert!(
        bad.is_err(),
        "As Foretold with 1 time counter must reject MV 3 Divination for {{0}}"
    );

    // MV 1 Shock MUST succeed for {0}.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                alternative_cost_source: Some(as_foretold_id),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(life_of(&game, BOB), 18.into());
}

// =========================================================================
// 2. CastPermissionRule::ZoneCastExt max_mv + own_turn_only (Arcade Gannon)
// =========================================================================

#[test]
fn arcade_gannon_enforces_quest_counter_max_mv_and_own_turn_only() {
    let vocab = test_vocab();
    let arcade = compile_card(
        &vocab,
        "Arcade Gannon",
        "Legendary Creature — Human Scientist",
        Some("{2}{W}{U}"),
        Some(("2", "3")),
        "Whenever another Human you control enters, put a quest counter on Arcade Gannon.\n{T}: Draw a card, then discard a card.\nOnce during each of your turns, you may cast an artifact or Human spell from your graveyard with mana value less than or equal to the number of quest counters on Arcade Gannon.",
    );
    let human_entry = compile_card(
        &vocab,
        "Town Scout",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let mv1_artifact = compile_card(&vocab, "Sol Relic", "Artifact", Some("{1}"), None, "");
    let mv2_artifact = compile_card(&vocab, "Heavy Signet", "Artifact", Some("{2}"), None, "");
    let flash_human = compile_card(
        &vocab,
        "Ambush Human",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "Flash",
    );

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: arcade,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: human_entry,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mv1_artifact,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mv2_artifact,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: flash_human,
            },
        ],
        &[
            (ALICE, ManaType::White, 5),
            (ALICE, ManaType::Colourless, 5),
        ],
    );

    // Cast Town Scout so Arcade Gannon gains exactly 1 quest counter.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 2).id(),
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game); // Town Scout enters, triggers Arcade Gannon
    let game = resolve_top(&game); // Arcade Gannon trigger puts 1 quest counter

    // MV 2 artifact from graveyard MUST be rejected when Arcade Gannon has 1 quest counter.
    let bad_mv2 = try_advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 4).id(),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    );
    assert!(
        bad_mv2.is_err(),
        "Arcade Gannon with 1 quest counter must reject MV 2 artifact from graveyard"
    );

    // MV 1 artifact from graveyard MUST succeed on Alice's turn.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 3).id(),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(object(&game, 3).zone(), ObjectZone::Battlefield);

    let vocab2 = test_vocab();
    let arcade2 = compile_card(
        &vocab2,
        "Arcade Gannon",
        "Legendary Creature — Human Scientist",
        Some("{2}{W}{U}"),
        Some(("2", "3")),
        "Whenever another Human you control enters, put a quest counter on Arcade Gannon.\n{T}: Draw a card, then discard a card.\nOnce during each of your turns, you may cast an artifact or Human spell from your graveyard with mana value less than or equal to the number of quest counters on Arcade Gannon.",
    );
    let flash_human2 = compile_card(
        &vocab2,
        "Ambush Human",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "Flash",
    );
    let flash_human_entry = compile_card(
        &vocab2,
        "Quick Scout",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "Flash",
    );
    let bob_turn = start_game_at(
        vocab2,
        BOB,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: arcade2,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: flash_human_entry,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: flash_human2,
            },
        ],
        &[(ALICE, ManaType::White, 4)],
    );
    // Bob passes priority to Alice in Bob's PrecombatMain.
    let bob_turn = pass(&bob_turn);
    // Alice flashes in Quick Scout so Arcade Gannon gets 1 quest counter on Bob's turn.
    let bob_turn = advance(
        &bob_turn,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&bob_turn, 2).id(),
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    let bob_turn = resolve_top(&bob_turn); // Quick Scout enters -> Arcade trigger
    let bob_turn = resolve_top(&bob_turn); // Arcade gets 1 quest counter
    // Bob gets priority after stack empties, passes to Alice.
    let bob_turn = pass(&bob_turn);
    // Even with 1 quest counter and Flash, Alice MUST NOT cast Ambush Human from graveyard on Bob's turn!
    let bad_opp_turn = try_advance(
        &bob_turn,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&bob_turn, 3).id(),
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    );
    assert!(
        bad_opp_turn.is_err(),
        "Arcade Gannon's 'Once during each of your turns' must reject graveyard casts on opponent's turn"
    );
}

// =========================================================================
// 3. StaticDamageRule::MinimumLifeTotal when life < floor (Ali from Cairo)
// =========================================================================

#[test]
fn ali_from_cairo_does_not_block_damage_when_already_below_one() {
    let vocab = test_vocab();
    let ali = compile_card(
        &vocab,
        "Ali from Cairo",
        "Creature — Human",
        Some("{2}{R}{R}"),
        Some(("0", "1")),
        "Damage that would reduce your life total to less than 1 reduces it to 1 instead.",
    );
    let platinum = compile_card(
        &vocab,
        "Platinum Angel",
        "Artifact Creature — Angel",
        Some("{7}"),
        Some(("4", "4")),
        "Flying\nYou can't lose the game and your opponents can't win the game.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let lose_five = compile_card(
        &vocab,
        "Dark Pact",
        "Sorcery",
        Some("{B}"),
        None,
        "You lose 5 life.",
    );

    let game = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        3,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ali,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: platinum,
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
                program: lose_five,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Black, 2), (BOB, ManaType::Red, 4)],
    );

    // Alice passes to Bob; Bob bolts Alice at 3 life -> capped at 1 life.
    let game = pass(&game);
    let game = advance(
        &game,
        BOB,
        GameCommand::CastPaid {
            spell: object(&game, 3).id(),
            target: TargetRef::Player(ALICE),
            payment: pay_mana(&[(ManaType::Red, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life_of(&game, ALICE),
        1.into(),
        "damage from 3 life caps at 1"
    );

    // Alice loses 5 life (not damage) -> drops to -4 life, survives via Platinum Angel.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 4).id(),
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(life_of(&game, ALICE), (-4).into());

    // Bob bolts Alice at -4 life -> already below 1, so Ali from Cairo MUST NOT prevent the 3 damage.
    let game = pass(&game);
    let game = advance(
        &game,
        BOB,
        GameCommand::CastPaid {
            spell: object(&game, 5).id(),
            target: TargetRef::Player(ALICE),
            payment: pay_mana(&[(ManaType::Red, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life_of(&game, ALICE),
        (-7).into(),
        "when life is already below 1, Ali from Cairo must let damage reduce life normally"
    );
}

// =========================================================================
// 4. StaticDrawRule::ModifyDraw skip_first_draw_step (Alhammarret's Archive)
// =========================================================================

#[test]
fn alhammarrets_archive_skips_turn_draw_step_even_after_upkeep_draw() {
    let vocab = test_vocab();
    let archive = compile_card(
        &vocab,
        "Alhammarret's Archive",
        "Legendary Artifact",
        Some("{5}"),
        None,
        "If you would gain life, you gain twice that much life instead.\nIf you would draw a card except the first one you draw in each of your draw steps, draw two cards instead.",
    );
    let cantrip = compile_card(
        &vocab,
        "Quick Draw",
        "Instant",
        Some("{U}"),
        None,
        "Draw a card.",
    );

    let game = start_game_at(
        vocab,
        ALICE,
        Step::Upkeep,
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
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cantrip.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cantrip,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
    );

    // Upkeep: cast Quick Draw -> draws 2 cards (hand goes 2 -> 1 cast -> 3 after drawing 2).
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 2).id(),
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        3,
        "upkeep draw should be doubled to 2 cards"
    );

    // Advance from Upkeep into Draw step -> turn-based draw MUST draw exactly 1 card, not 2!
    let game = pass_until_step(game, ALICE, Step::Draw);
    assert_eq!(
        hand_count(&game, ALICE),
        4,
        "first draw in draw step must stay 1 card even after an upkeep draw"
    );
}

// =========================================================================
// 5. ObjectFilterFlags::SUSPECTED LKI after sacrifice (Agency Coroner)
// =========================================================================

#[test]
fn agency_coroner_draws_two_when_sacrificing_suspected_creature() {
    let vocab = test_vocab();
    let coroner = compile_card(
        &vocab,
        "Agency Coroner",
        "Creature — Human Detective",
        Some("{4}{B}"),
        Some(("3", "6")),
        "{2}{B}, Sacrifice another creature: Draw a card. If the sacrificed creature was suspected, draw two cards instead.",
    );
    let suspect_spell = compile_card(
        &vocab,
        "Point the Finger",
        "Sorcery",
        Some("{B}"),
        None,
        "Suspect target creature.",
    );
    let bear = compile_card(
        &vocab,
        "Plain Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: coroner,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: suspect_spell,
            },
        ],
        &[
            (ALICE, ManaType::Black, 4),
            (ALICE, ManaType::Colourless, 4),
        ],
    );

    // Suspect Bear #3.
    let bear3_id = object(&game, 3).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 4).id(),
            target: TargetRef::Object(bear3_id),
            payment: pay_mana(&[(ManaType::Black, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(hand_count(&game, ALICE), 0);

    let coroner_id = object(&game, 1).id();
    let ability = game
        .execution()
        .copiable_program(coroner_id)
        .expect("coroner program")
        .activated[0]
        .id;

    // Sacrifice non-suspected Bear #2 -> draw 1 card.
    let bear2_id = object(&game, 2).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: coroner_id,
            ability,
            granting_effect: None,
            target: None,
            objects: vec![bear2_id],
            payment: pay_mana(&[(ManaType::Colourless, 2), (ManaType::Black, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        1,
        "sacrificing non-suspected creature must draw 1 card"
    );

    // Sacrifice suspected Bear #3 -> LKI suspected matches -> draw 2 cards (total 3).
    let bear3_id = object(&game, 3).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: coroner_id,
            ability,
            granting_effect: None,
            target: None,
            objects: vec![bear3_id],
            payment: pay_mana(&[(ManaType::Colourless, 2), (ManaType::Black, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        3,
        "sacrificing suspected creature must draw 2 cards via LKI"
    );
}

// =========================================================================
// 6. "if you cast it from anywhere other than your hand" (Alex Wilder)
// =========================================================================

#[test]
fn alex_wilder_triggers_only_on_non_hand_casts_not_tokens_or_reanimation() {
    let vocab = test_vocab();
    let alex = compile_card(
        &vocab,
        "Alex Wilder, Runaway",
        "Legendary Creature — Human",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Whenever a creature you control enters, if you cast it from anywhere other than your hand, it gets +2/+0 and gains haste until end of turn.",
    );
    let hand_bear = compile_card(
        &vocab,
        "Hand Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let make_token = compile_card(
        &vocab,
        "Call Soldier",
        "Sorcery",
        Some("{W}"),
        None,
        "Create a 1/1 white Soldier creature token.",
    );
    let zombify = compile_card(
        &vocab,
        "Zombify",
        "Sorcery",
        Some("{3}{B}"),
        None,
        "Return target creature card from your graveyard to the battlefield.",
    );
    let reanimate_bear = compile_card(
        &vocab,
        "Grave Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let escape_bear = compile_card(
        &vocab,
        "Escaping Bear",
        "Creature — Bear",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Escape—{1}{R}, Exile two other cards from your graveyard.",
    );

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: alex,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hand_bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_token,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: zombify,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: reanimate_bear,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: escape_bear,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Colourless, 8),
        ],
    );

    // 1) Normal cast from hand -> does NOT trigger Alex Wilder.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 2).id(),
            payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.execution().window().entries().is_empty(),
        "casting from hand must not trigger Alex Wilder"
    );

    // 2) Token creation -> does NOT trigger Alex Wilder.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 3).id(),
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.execution().window().entries().is_empty(),
        "creating a creature token must not trigger Alex Wilder"
    );

    // 3) Reanimation via Zombify -> does NOT trigger Alex Wilder.
    let grave_bear_id = object(&game, 5).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 4).id(),
            target: TargetRef::Object(grave_bear_id),
            payment: pay_mana(&[(ManaType::Colourless, 3), (ManaType::Black, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.execution().window().entries().is_empty(),
        "reanimating from graveyard must not trigger Alex Wilder"
    );

    // 4) Casting Escaping Bear via Escape from graveyard -> DOES trigger Alex Wilder (+2/+0, haste).
    let fuel1 = object(&game, 7).id();
    let fuel2 = object(&game, 8).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)]),
                use_alternative: true,
                objects: vec![CastResource::Escape(fuel1), CastResource::Escape(fuel2)],
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game); // Escaping Bear enters -> Alex Wilder triggers
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "casting from graveyard via Escape must trigger Alex Wilder"
    );
    let game = resolve_top(&game); // Resolve Alex Wilder trigger
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let view = eval.get(object(&game, 6).id()).expect("escaping bear view");
    let pt = view.power_toughness.as_ref().expect("pt");
    assert_eq!(pt.derived.power, 4.into(), "should get +2/+0 to 4 power");
    assert_eq!(pt.derived.toughness, 2.into());
    assert!(
        view.has_keyword(KeywordAbility::Haste),
        "should gain haste until end of turn"
    );
}

// =========================================================================
// 7. DuringDeclareAttackersIfAttacked (Deep Wood)
// =========================================================================

#[test]
fn deep_wood_only_castable_by_attacked_player_not_planeswalker_or_attacker() {
    let vocab = test_vocab();
    let deep_wood = compile_card(
        &vocab,
        "Deep Wood",
        "Instant",
        Some("{1}{G}"),
        None,
        "Cast this spell only during the declare attackers step and only if you've been attacked this step.\nPrevent all damage that would be dealt to you this turn by attacking creatures.",
    );
    let bear = compile_card(
        &vocab,
        "Attacking Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Haste",
    );
    let pw = make_planeswalker(&vocab, 3);

    // Scenario A: Bob attacks Alice's planeswalker -> Alice is NOT attacked -> Deep Wood rejected.
    let game_pw = start_game_at(
        vocab.clone(),
        BOB,
        Step::DeclareAttackers,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pw,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: deep_wood.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: deep_wood.clone(),
            },
        ],
        &[
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::Green, 2),
            (BOB, ManaType::Colourless, 2),
        ],
    );
    let attacker_id = object(&game_pw, 1).id();
    let pw_id = object(&game_pw, 2).id();
    let game_pw = reply(
        &game_pw,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: attacker_id,
            defender: ALICE,
            defending_planeswalker: Some(pw_id),
        }]),
    );
    // Bob (the attacking player) MUST NOT cast Deep Wood.
    assert!(
        try_advance(
            &game_pw,
            BOB,
            GameCommand::CastUntargeted {
                spell: object(&game_pw, 4).id(),
                payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)]),
            },
        )
        .is_err(),
        "attacking player must not be allowed to cast Deep Wood"
    );
    // Bob passes priority to Alice.
    let game_pw = pass(&game_pw);
    // Alice (only her planeswalker is attacked, NOT Alice) MUST NOT cast Deep Wood.
    assert!(
        try_advance(
            &game_pw,
            ALICE,
            GameCommand::CastUntargeted {
                spell: object(&game_pw, 3).id(),
                payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)]),
            },
        )
        .is_err(),
        "Deep Wood must be rejected when only a planeswalker is attacked"
    );

    // Scenario B: Bob attacks Alice directly -> Alice CAN cast Deep Wood (Bob still cannot).
    let game_direct = start_game_at(
        vocab,
        BOB,
        Step::DeclareAttackers,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: deep_wood.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: deep_wood,
            },
        ],
        &[
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::Green, 2),
            (BOB, ManaType::Colourless, 2),
        ],
    );
    let attacker_id = object(&game_direct, 1).id();
    let game_direct = reply(
        &game_direct,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: attacker_id,
            defender: ALICE,
            defending_planeswalker: None,
        }]),
    );
    assert!(
        try_advance(
            &game_direct,
            BOB,
            GameCommand::CastUntargeted {
                spell: object(&game_direct, 4).id(),
                payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)]),
            },
        )
        .is_err(),
        "attacker must still be rejected even when attacking opponent directly"
    );
    let game_direct = pass(&game_direct);
    let game_direct = advance(
        &game_direct,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game_direct, 3).id(),
            payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)]),
        },
    )
    .into_state();
    let game_direct = resolve_top(&game_direct);
    assert_eq!(object(&game_direct, 3).zone(), ObjectZone::Graveyard(ALICE));
}

// =========================================================================
// 8. EnteredFromZone(Graveyard) vs OpponentGraveyard (Archfiend's Vessel)
// =========================================================================

#[test]
fn archfiends_vessel_ignores_reanimation_from_opponents_graveyard() {
    let vocab = test_vocab();
    let vessel = compile_card(
        &vocab,
        "Archfiend's Vessel",
        "Creature — Human Cleric",
        Some("{B}"),
        Some(("1", "1")),
        "Lifelink\nWhen Archfiend's Vessel enters, if it entered from your graveyard or you cast it from your graveyard, exile it. If you do, create a 5/5 black Demon creature token with flying.",
    );
    let reanimate = compile_card(
        &vocab,
        "Reanimate",
        "Sorcery",
        Some("{B}"),
        None,
        "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
    );

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: vessel.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: vessel,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: reanimate.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: reanimate,
            },
        ],
        &[(ALICE, ManaType::Black, 4)],
    );

    // 1) Alice reanimates Bob's Archfiend's Vessel from BOB's graveyard -> must NOT exile or make Demon.
    let bob_vessel_id = object(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 3).id(),
            target: TargetRef::Object(bob_vessel_id),
            payment: pay_mana(&[(ManaType::Black, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    // Drain any intervening-if trigger if queued (there should be none, or it should not exile).
    let mut game = game;
    while !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Archfiend's Vessel reanimated from opponent's graveyard must remain on battlefield"
    );
    let bf_count_after_opp = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count();
    assert_eq!(
        bf_count_after_opp, 1,
        "no 5/5 Demon token may be created when reanimated from opponent's graveyard"
    );

    // 2) Alice reanimates her OWN Archfiend's Vessel from ALICE's graveyard -> exiles + makes 5/5 Demon!
    let alice_vessel_id = object(&game, 2).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 4).id(),
            target: TargetRef::Object(alice_vessel_id),
            payment: pay_mana(&[(ManaType::Black, 1)]).unwrap(),
        },
    )
    .into_state();
    let mut game = resolve_top(&game);
    while !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Archfiend's Vessel reanimated from your own graveyard must exile itself"
    );
    let bf_count_after_own = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count();
    assert_eq!(
        bf_count_after_own, 2,
        "5/5 Demon token should now exist alongside Bob's non-exiled Vessel"
    );
}

// =========================================================================
// 9. ExileIfDiesMode: Scorchmark (prevented) vs Pillar of Flame (PW & prevented)
// =========================================================================

#[test]
fn exile_if_dies_handles_prevented_scorchmark_and_pillar_of_flame_planeswalker() {
    let vocab = test_vocab();
    let scorchmark = compile_card(
        &vocab,
        "Scorchmark",
        "Instant",
        Some("{1}{R}"),
        None,
        "Scorchmark deals 2 damage to target creature. If that creature would die this turn, exile it instead.",
    );
    let pillar = compile_card(
        &vocab,
        "Pillar of Flame",
        "Sorcery",
        Some("{R}"),
        None,
        "Pillar of Flame deals 2 damage to any target. If a creature dealt damage this way would die this turn, exile it instead.",
    );
    let salve = compile_card(
        &vocab,
        "Prevent Shield",
        "Instant",
        Some("{W}"),
        None,
        "Prevent the next 3 damage that would be dealt to any target this turn.",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );
    let bear = compile_card(
        &vocab,
        "Target Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let pw = make_planeswalker(&vocab, 2);

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: pw,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: salve.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: scorchmark,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
            SeedCard {
                card: CardId(13),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pillar.clone(),
            },
            SeedCard {
                card: CardId(14),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: salve,
            },
            SeedCard {
                card: CardId(15),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pillar.clone(),
            },
            SeedCard {
                card: CardId(16),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(17),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pillar,
            },
        ],
        &[
            (ALICE, ManaType::White, 4),
            (ALICE, ManaType::Red, 6),
            (ALICE, ManaType::Black, 6),
            (ALICE, ManaType::Colourless, 6),
        ],
    );

    // Have Bob flash in 2-loyalty Planeswalker #2 so it enters with 2 loyalty counters.
    let game = pass(&game);
    let game = advance(
        &game,
        BOB,
        GameCommand::CastUntargeted {
            spell: object(&game, 2).id(),
            payment: None,
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution().counters_of_kind(
            object(&game, 2).id(),
            spellwake_engine::effects::CounterKind::Loyalty,
        ),
        2.into(),
        "Small Jace must enter with 2 loyalty counters"
    );

    // Sub-case A: Prevent Scorchmark's 2 damage to Bear #1, then Murder Bear #1 -> MUST BE EXILED!
    let bear1 = object(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 10).id(),
            target: TargetRef::Object(bear1),
            payment: pay_mana(&[(ManaType::White, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 11).id(),
            target: TargetRef::Object(bear1),
            payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Scorchmark damage was prevented so Bear #1 survives"
    );
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 12).id(),
            target: TargetRef::Object(bear1),
            payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Black, 2)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Exile,
        "Scorchmark's 'If that creature would die this turn' must exile even when damage was prevented"
    );

    // Sub-case B: Pillar of Flame deals 2 lethal damage to 2-loyalty Planeswalker #2 -> GRAVEYARD!
    let pw2 = object(&game, 2).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 13).id(),
            target: TargetRef::Object(pw2),
            payment: pay_mana(&[(ManaType::Red, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Pillar of Flame only exiles creatures, NOT planeswalkers"
    );

    // Sub-case C: Prevent Pillar of Flame's 2 damage to Bear #3, then Murder Bear #3 -> GRAVEYARD!
    let bear3 = object(&game, 3).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 14).id(),
            target: TargetRef::Object(bear3),
            payment: pay_mana(&[(ManaType::White, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 15).id(),
            target: TargetRef::Object(bear3),
            payment: pay_mana(&[(ManaType::Red, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(object(&game, 3).zone(), ObjectZone::Battlefield);
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 16).id(),
            target: TargetRef::Object(bear3),
            payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Black, 2)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Pillar of Flame 'dealt damage this way' must NOT exile a creature whose damage was prevented"
    );

    // Sub-case D: Unprevented Pillar of Flame on 2/2 Bear #4 -> EXILE!
    let bear4 = object(&game, 4).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&game, 17).id(),
            target: TargetRef::Object(bear4),
            payment: pay_mana(&[(ManaType::Red, 1)]).unwrap(),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Exile,
        "Unprevented Pillar of Flame on a 2/2 creature must exile it"
    );
}

// =========================================================================
// 10. ExtraActivationCost::DiscardCards { random: true } uses EntropyTape
// =========================================================================

#[test]
fn sonic_burst_random_discard_uses_entropy_tape() {
    let vocab = test_vocab();
    let sonic_burst = compile_card(
        &vocab,
        "Sonic Burst",
        "Instant",
        Some("{1}{R}"),
        None,
        "As an additional cost to cast this spell, discard a card at random.\nSonic Burst deals 4 damage to any target.",
    );

    let mut discarded_cards = BTreeSet::new();
    for seed_word in [0u64, 1, 2, 3, 4, 5, 85, 170, 250] {
        let base = start_game(
            vocab.clone(),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: sonic_burst.clone(),
                },
                SeedCard {
                    card: CardId(11),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(12),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(13),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
            ],
            &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 1)],
        )
        .with_entropy(EntropyTape::new(vec![seed_word; 16]));

        let entropy_before = base.entropy().cloned();
        let after = advance(
            &base,
            ALICE,
            GameCommand::CastPaid {
                spell: object(&base, 1).id(),
                target: TargetRef::Player(BOB),
                payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)]).unwrap(),
            },
        )
        .into_state();
        assert_ne!(
            after.entropy(),
            entropy_before.as_ref(),
            "random discard additional cost must consume entropy from GameState"
        );
        let discarded: Vec<u64> = [11u64, 12, 13]
            .into_iter()
            .filter(|&cid| object(&after, cid).zone() == ObjectZone::Graveyard(ALICE))
            .collect();
        assert_eq!(discarded.len(), 1, "exactly one card must be discarded");
        discarded_cards.insert(discarded[0]);

        let resolved = resolve_top(&after);
        assert_eq!(life_of(&resolved, BOB), 16.into());
    }

    assert_eq!(
        discarded_cards.len(),
        3,
        "distinct EntropyTapes must be able to randomly discard all 3 cards in hand, got {discarded_cards:?}"
    );

    // Exhausted entropy tape must surface an EntropyError rather than masking it as InvalidCastResource.
    let exhausted = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sonic_burst,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 1)],
    )
    .with_entropy(EntropyTape::new(vec![]));
    let err = try_advance(
        &exhausted,
        ALICE,
        GameCommand::CastPaid {
            spell: object(&exhausted, 1).id(),
            target: TargetRef::Player(BOB),
            payment: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)]).unwrap(),
        },
    )
    .expect_err("exhausted entropy tape must reject random discard");
    assert!(
        matches!(
            err,
            spellwake_engine::game::GameError::Effect(
                spellwake_engine::effects::EffectError::Window(
                    spellwake_engine::stack_window::StackWindowError::Objects(
                        spellwake_engine::object_identity::ObjectIdentityError::Entropy(_)
                    )
                )
            )
        ),
        "expected preserved EntropyError, got {err:?}"
    );
}
