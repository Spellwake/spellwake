//! Phase 1 Stage 2 Closure live `GameState` E2E tests:
//! 1. *Coram, the Undertaker* (`CastPermissionZone::Graveyard` + `any_zone_owner: true` +
//!    `from_library_this_turn` enforcement, plus +X/+0 CDA and attack mill trigger).
//! 2. *Eye for an Eye* (`SubjectRef::Each` `OfPlayerChoice` damage reflection, one-shot).
//! 3. *Swimmer in Nightmares* (`ValueExpr::AnyPlayerMaxCount` single-graveyard threshold).
//! 4. *Liliana's Talent* (`DamageTriggerRecipient::AttachedPermanent` destroying the damaging
//!    creature, not the enchanted planeswalker).
//! 5. UB creature subtype closure in `evaluate_catalog_support` over a base CR-20260925 vocabulary.
//! 6. Canonical `reversible_card` Omen lookup when root `oracle_id` is absent.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

use spellwake_card_programs::{
    catalog_support::{evaluate_catalog_support, vocabulary_with_extra_subtypes},
    v2_lowering::{compile_v2_with_inventory, compile_v2_with_reason},
};
use spellwake_content::{BulkMetadata, CatalogFace, Inventory, InventoryCard, inventory};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Ashiok",
        "Bear",
        "Dragon",
        "Elf",
        "Goblin",
        "Human",
        "Jace",
        "Merfolk",
        "Nightmare",
        "Warrior",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    let base = CreatureTypeVocabulary::new("phase1-stage2-closure".into(), [41u8; 32], members)
        .expect("vocab");
    Arc::new(vocabulary_with_extra_subtypes(&base))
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
        scryfall_id: format!("phase1-{name}"),
        oracle_id: Some(format!("oracle-phase1-{name}")),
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
        required_by_base_formats: true,
        program_evidence: "phase1-stage2-closure",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn compile_planeswalker(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: &str,
    loyalty: &str,
    oracle_text: &str,
) -> Program {
    let oid = format!("oracle-pw-{name}");
    let card = InventoryCard {
        scryfall_id: format!("pw-{name}"),
        oracle_id: Some(oid),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            mana_cost: Some(mana_cost.to_owned()),
            power: None,
            toughness: None,
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "phase1-stage2-closure",
    };
    let inv = Inventory::single_custom(
        card.clone(),
        vec![Some(loyalty.to_owned())],
        vec![None],
        None,
        vec![],
    );
    let program = compile_v2_with_inventory(&card, Some(&inv), vocab, true)
        .unwrap_or_else(|e| panic!("failed to compile planeswalker {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate planeswalker {name}: {e:?}"));
    program
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    step: Step,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let seats = vec![ALICE, BOB];
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(5000 * (idx as u64 + 1) + i as u64),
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
        "phase1-stage2-closure".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "phase1-stage2-closure-v1".into(),
        "phase1-stage2-closure".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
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
    );
    GameState::initialize_scheduled(GameId(9101), context, seed, TurnStart { number: 1, step })
        .expect("init game")
        .into_state()
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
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
            "expected priority, got {:?}, pending={:?}",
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

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..64 {
        if let Some(pending) = game.pending_decision() {
            if let RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(
                domain,
            )) = pending.frame()
            {
                let order = domain.domain().to_vec();
                game = reply(&game, DecisionReply::OrderGraveyard(order));
                continue;
            }
            break;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    game
}

fn pay_mana(spec: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: spec
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

#[test]
fn coram_the_undertaker_live_cda_mill_and_opponent_graveyard_play() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let coram = compile_card(
                &vocab,
                "Coram, the Undertaker",
                "Legendary Creature \u{2014} Human Warrior",
                Some("{1}{B}{R}{G}"),
                Some(("0", "5")),
                "Coram gets +X/+0, where X is the greatest power among creature cards in all graveyards.\nWhenever Coram attacks, each player mills a card.\nDuring each of your turns, you may play a land and cast a spell from among cards in graveyards that were put there from libraries this turn.",
            );
            let giant_in_gy = compile_card(
                &vocab,
                "Graveyard Colossus",
                "Creature \u{2014} Bear",
                Some("{3}{G}"),
                Some(("6", "6")),
                "",
            );
            let old_gy_spell = compile_card(
                &vocab,
                "Prior Turn Elf",
                "Creature \u{2014} Elf",
                Some("{G}"),
                Some(("1", "1")),
                "",
            );
            let milled_land = compile_card(
                &vocab,
                "Forest",
                "Basic Land \u{2014} Forest",
                None,
                None,
                "",
            );
            let milled_spell = compile_card(
                &vocab,
                "Milled Bear",
                "Creature \u{2014} Bear",
                Some("{1}{G}"),
                Some(("2", "2")),
                "",
            );
            let mill_two_opp = compile_card(
                &vocab,
                "Thought Scour Probe",
                "Sorcery",
                Some("{U}"),
                None,
                "Target opponent mills two cards.",
            );

            let cards = vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: coram,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: giant_in_gy,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: old_gy_spell,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: milled_land,
                },
                SeedCard {
                    card: CardId(5),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: milled_spell,
                },
                SeedCard {
                    card: CardId(6),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mill_two_opp,
                },
            ];

            let mut game = start_game(
                vocab,
                ALICE,
                Step::PrecombatMain,
                cards,
                &[
                    (ALICE, ManaType::Blue, 1),
                    (ALICE, ManaType::Green, 5),
                    (ALICE, ManaType::Colourless, 5),
                ],
            );

            // 1. Verify Coram's +X/+0 CDA reads max power (6) from opponent's graveyard -> 6/5.
            let coram_id = object(&game, 1).id();
            let eval = game
                .execution()
                .evaluated_characteristics()
                .expect("evaluated");
            let coram_view = eval.get(coram_id).expect("coram on battlefield");
            let coram_pt = &coram_view.power_toughness.as_ref().expect("pt").derived;
            assert_eq!(coram_pt.power, RulesInteger::from(6));
            assert_eq!(coram_pt.toughness, RulesInteger::from(5));

            // 2. Pre-existing card in Bob's graveyard (not put there from library this turn) MUST be rejected.
            let old_id = object(&game, 3).id();
            let reject_old = game.advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastUntargeted {
                    spell: old_id,
                    payment: Some(pay_mana(&[(ManaType::Green, 1)])),
                },
            });
            assert!(
                reject_old.is_err(),
                "Coram must NOT allow casting a card that was not put into a graveyard from a library this turn"
            );

            // 3. Mill 2 cards from Bob's library into Bob's graveyard (milled_spell + milled_land).
            let mill_id = object(&game, 6).id();
            game = advance(
                &game,
                ALICE,
                GameCommand::CastPaid {
                    spell: mill_id,
                    target: TargetRef::Player(BOB),
                    payment: pay_mana(&[(ManaType::Blue, 1)]),
                },
            )
            .into_state();
            game = resolve_stack(game);

            assert_eq!(
                object(&game, 4).zone(),
                ObjectZone::Graveyard(BOB),
                "Forest must be in Bob's graveyard after mill"
            );
            assert_eq!(
                object(&game, 5).zone(),
                ObjectZone::Graveyard(BOB),
                "Milled Bear must be in Bob's graveyard after mill"
            );

            // 4. Alice plays the milled Forest from Bob's graveyard!
            let land_id = object(&game, 4).id();
            game = advance(&game, ALICE, GameCommand::PlayLand { land: land_id }).into_state();
            assert_eq!(
                object(&game, 4).zone(),
                ObjectZone::Battlefield,
                "Coram must allow Alice to play a land put into Bob's graveyard from a library this turn"
            );

            // 5. Alice casts the milled Bear from Bob's graveyard!
            let bear_id = object(&game, 5).id();
            game = advance(
                &game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: bear_id,
                    payment: Some(pay_mana(&[
                        (ManaType::Colourless, 1),
                        (ManaType::Green, 1),
                    ])),
                },
            )
            .into_state();
            game = resolve_stack(game);
            assert_eq!(
                object(&game, 5).zone(),
                ObjectZone::Battlefield,
                "Coram must allow Alice to cast a spell put into Bob's graveyard from a library this turn"
            );
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn eye_for_an_eye_live_damage_reflection_and_one_shot() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let eye = compile_card(
                &vocab,
                "Eye for an Eye",
                "Instant",
                Some("{W}{W}"),
                None,
                "The next time a source of your choice would deal damage to you this turn, instead that source deals that much damage to you and Eye for an Eye deals that much damage to that source's controller.",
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
            let pinger = compile_card(
                &vocab,
                "Goblin Pinger",
                "Creature \u{2014} Goblin",
                Some("{1}{R}"),
                Some(("1", "1")),
                "Haste\n{T}: This creature deals 1 damage to any target.",
            );
            let ping_ability_id = pinger.activated[0].id;

            let cards = vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: eye,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bolt1,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bolt2,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: pinger,
                },
            ];

            let mut game = start_game(
                vocab,
                ALICE,
                Step::PrecombatMain,
                cards,
                &[(ALICE, ManaType::White, 2), (BOB, ManaType::Red, 2)],
            );

            // Alice passes priority; Bob casts Lightning Bolt #1 targeting Alice.
            game = pass(&game);
            let bolt1_hand = object(&game, 2).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastPaid {
                    spell: bolt1_hand,
                    target: TargetRef::Player(ALICE),
                    payment: pay_mana(&[(ManaType::Red, 1)]),
                },
            )
            .into_state();
            let bolt1_stack = object(&game, 2).id();
            let pinger_id = object(&game, 4).id();
            let bolt2_hand = object(&game, 3).id();

            // Bob passes priority on his bolt; Alice responds with Eye for an Eye.
            game = pass(&game);
            let eye_id = object(&game, 1).id();
            game = advance(
                &game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: eye_id,
                    payment: Some(pay_mana(&[(ManaType::White, 2)])),
                },
            )
            .into_state();

            // Pass both players so Eye for an Eye resolves and prompts CR 609.7a source choice.
            game = pass(&game);
            game = pass(&game);
            let pending = game
                .pending_decision()
                .expect("Eye for an Eye must prompt DamageSourceChoice on resolution (CR 609.7a)");
            let RuleFrame::DamageSourceChoice(frame) = pending.frame() else {
                panic!(
                    "expected RuleFrame::DamageSourceChoice, got {:?}",
                    pending.frame()
                );
            };
            let bolt1_source = spellwake_engine::damage::DamageSourceId::Object(bolt1_stack);
            let pinger_source = spellwake_engine::damage::DamageSourceId::Object(pinger_id);
            let hidden_bolt2 = spellwake_engine::damage::DamageSourceId::Object(bolt2_hand);
            assert!(
                frame.sources().contains(&bolt1_source),
                "Lightning Bolt on the stack must be a legal CR 609.7a source"
            );
            assert!(
                frame.sources().contains(&pinger_source),
                "Goblin Pinger on the battlefield must be a legal CR 609.7a source"
            );
            assert!(
                !frame.sources().contains(&hidden_bolt2),
                "hidden card in Bob's hand must NOT be choosable under CR 609.7a"
            );

            // Alice chooses Bob's Lightning Bolt on the stack (NOT Goblin Pinger).
            game = reply(&game, DecisionReply::ChooseDamageSource(bolt1_source));

            // Before Bolt #1 resolves, Alice passes and Bob pings Alice with the NON-chosen Goblin Pinger.
            game = pass(&game);
            game = advance(
                &game,
                BOB,
                GameCommand::ActivateAbility {
                    source: pinger_id,
                    ability: ping_ability_id,
                    target: TargetRef::Player(ALICE),
                    payment: None,
                },
            )
            .into_state();
            // Resolve only the Goblin Pinger ability (top of stack).
            game = pass(&game);
            game = pass(&game);
            assert_eq!(
                game.execution().life_total(ALICE),
                Some(&RulesInteger::from(19)),
                "Alice takes 1 damage from Bob's non-chosen Goblin Pinger"
            );
            assert_eq!(
                game.execution().life_total(BOB),
                Some(&RulesInteger::from(20)),
                "Non-chosen source must NOT be reflected by Eye for an Eye"
            );

            // Now resolve the chosen Lightning Bolt #1 on the stack.
            game = resolve_stack(game);
            assert_eq!(
                game.execution().life_total(ALICE),
                Some(&RulesInteger::from(16)),
                "Alice still takes 3 damage from Bob's chosen Lightning Bolt"
            );
            assert_eq!(
                game.execution().life_total(BOB),
                Some(&RulesInteger::from(17)),
                "Eye for an Eye deals 3 reflected damage to Bob for the chosen source"
            );

            // Second Lightning Bolt: neither chosen nor unspent, so only Alice takes damage.
            game = pass(&game);
            let bolt2_id = object(&game, 3).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastPaid {
                    spell: bolt2_id,
                    target: TargetRef::Player(ALICE),
                    payment: pay_mana(&[(ManaType::Red, 1)]),
                },
            )
            .into_state();
            game = resolve_stack(game);

            assert_eq!(
                game.execution().life_total(ALICE),
                Some(&RulesInteger::from(13)),
                "Alice takes 3 damage from second Lightning Bolt"
            );
            assert_eq!(
                game.execution().life_total(BOB),
                Some(&RulesInteger::from(17)),
                "Eye for an Eye must not reflect a later unchosen bolt"
            );
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn eye_for_an_eye_reflects_when_damage_cant_be_prevented_and_emits_no_prevention() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let eye = compile_card(
                &vocab,
                "Eye for an Eye",
                "Instant",
                Some("{W}{W}"),
                None,
                "The next time a source of your choice would deal damage to you this turn, instead that source deals that much damage to you and Eye for an Eye deals that much damage to that source's controller.",
            );
            let flaring_pain = compile_card(
                &vocab,
                "Flaring Pain",
                "Instant",
                Some("{1}{R}"),
                None,
                "Damage can't be prevented this turn.",
            );
            let bolt = compile_card(
                &vocab,
                "Lightning Bolt",
                "Instant",
                Some("{R}"),
                None,
                "Lightning Bolt deals 3 damage to any target.",
            );

            let cards = vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: eye,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: flaring_pain,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ];

            let mut game = start_game(
                vocab,
                ALICE,
                Step::PrecombatMain,
                cards,
                &[
                    (ALICE, ManaType::White, 2),
                    (BOB, ManaType::Red, 2),
                    (BOB, ManaType::Colourless, 1),
                ],
            );

            // Alice passes priority; Bob casts Flaring Pain ("Damage can't be prevented this turn.").
            game = pass(&game);
            let flaring_id = object(&game, 2).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastUntargeted {
                    spell: flaring_id,
                    payment: Some(pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)])),
                },
            )
            .into_state();
            game = resolve_stack(game);
            assert_eq!(game.execution().life_total(BOB), Some(&RulesInteger::from(20)));

            // Bob casts Lightning Bolt at Alice while damage can't be prevented.
            game = pass(&game);
            let bolt_hand = object(&game, 3).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastPaid {
                    spell: bolt_hand,
                    target: TargetRef::Player(ALICE),
                    payment: pay_mana(&[(ManaType::Red, 1)]),
                },
            )
            .into_state();
            let bolt_stack = object(&game, 3).id();

            // Bob passes priority; Alice responds with Eye for an Eye and chooses Lightning Bolt.
            game = pass(&game);
            let eye_id = object(&game, 1).id();
            game = advance(
                &game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: eye_id,
                    payment: Some(pay_mana(&[(ManaType::White, 2)])),
                },
            )
            .into_state();
            game = pass(&game);
            game = pass(&game);
            let bolt_source = spellwake_engine::damage::DamageSourceId::Object(bolt_stack);
            game = reply(&game, DecisionReply::ChooseDamageSource(bolt_source));

            // Resolve the bolt step by step, inspecting emitted occurrences for StaticDamagePrevented.
            let mut saw_static_prevention = false;
            for _ in 0..16 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                    game.execution().window().phase()
                else {
                    break;
                };
                let cand = advance(&game, holder, GameCommand::Pass);
                for rec in &cand.rules_journal().records {
                    if let spellwake_engine::occurrence::RulesRecord::Event(ev) = rec {
                        for occ in &ev.occurrences {
                            if matches!(
                                occ.value,
                                spellwake_engine::occurrence::RulesOccurrence::StaticDamagePrevented { .. }
                            ) {
                                saw_static_prevention = true;
                            }
                        }
                    }
                }
                game = cand.into_state();
            }

            assert!(
                !saw_static_prevention,
                "Eye for an Eye is a non-preventing replacement effect and must not emit StaticDamagePrevented"
            );
            assert_eq!(
                game.execution().life_total(ALICE),
                Some(&RulesInteger::from(17)),
                "Alice still takes 3 damage from Bob's Lightning Bolt"
            );
            assert_eq!(
                game.execution().life_total(BOB),
                Some(&RulesInteger::from(17)),
                "Eye for an Eye must still reflect 3 damage to Bob even when damage can't be prevented"
            );
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn swimmer_in_nightmares_live_single_graveyard_threshold() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let swimmer = compile_card(
                &vocab,
                "Swimmer in Nightmares",
                "Creature \u{2014} Nightmare Merfolk",
                Some("{2}{U}"),
                Some(("1", "4")),
                "This creature gets +3/+0 as long as there are ten or more cards in a single graveyard.\nThis creature can't be blocked as long as you control an Ashiok planeswalker.",
            );

            // Case 1: 5 in Alice's gy + 5 in Bob's gy (10 total, max single = 5) -> 1/4!
            let mut split_cards = vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swimmer.clone(),
            }];
            for i in 0..5 {
                split_cards.push(SeedCard {
                    card: CardId(100 + i),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: Program::artifact(None, vec![]),
                });
                split_cards.push(SeedCard {
                    card: CardId(200 + i),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: Program::artifact(None, vec![]),
                });
            }
            let game_split = start_game(
                Arc::clone(&vocab),
                ALICE,
                Step::PrecombatMain,
                split_cards,
                &[],
            );
            let sw_split = object(&game_split, 1).id();
            let eval_split = game_split.execution().evaluated_characteristics().unwrap();
            assert_eq!(
                eval_split
                    .get(sw_split)
                    .unwrap()
                    .power_toughness
                    .as_ref()
                    .unwrap()
                    .derived
                    .power,
                RulesInteger::from(1),
                "5+5 split across two graveyards must NOT satisfy ten or more in a single graveyard"
            );

            // Case 2: 10 cards in Alice's graveyard -> 4/4!
            let mut alice10_cards = vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swimmer.clone(),
            }];
            for i in 0..10 {
                alice10_cards.push(SeedCard {
                    card: CardId(300 + i),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: Program::artifact(None, vec![]),
                });
            }
            let game_a10 = start_game(
                Arc::clone(&vocab),
                ALICE,
                Step::PrecombatMain,
                alice10_cards,
                &[],
            );
            let sw_a10 = object(&game_a10, 1).id();
            let eval_a10 = game_a10.execution().evaluated_characteristics().unwrap();
            assert_eq!(
                eval_a10
                    .get(sw_a10)
                    .unwrap()
                    .power_toughness
                    .as_ref()
                    .unwrap()
                    .derived
                    .power,
                RulesInteger::from(4),
                "10 cards in controller's graveyard must grant +3/+0"
            );

            // Case 3: 10 cards in Bob's graveyard -> 4/4!
            let mut bob10_cards = vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swimmer,
            }];
            for i in 0..10 {
                bob10_cards.push(SeedCard {
                    card: CardId(400 + i),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: Program::artifact(None, vec![]),
                });
            }
            let game_b10 = start_game(vocab, ALICE, Step::PrecombatMain, bob10_cards, &[]);
            let sw_b10 = object(&game_b10, 1).id();
            let eval_b10 = game_b10.execution().evaluated_characteristics().unwrap();
            assert_eq!(
                eval_b10
                    .get(sw_b10)
                    .unwrap()
                    .power_toughness
                    .as_ref()
                    .unwrap()
                    .derived
                    .power,
                RulesInteger::from(4),
                "10 cards in opponent's graveyard must grant +3/+0"
            );
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn lilianas_talent_live_destroys_creature_damaging_enchanted_planeswalker() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let talent = compile_card(
                &vocab,
                "Liliana's Talent",
                "Enchantment \u{2014} Aura",
                Some("{B}{B}"),
                None,
                "Enchant planeswalker\nEnchanted planeswalker has \"[\u{2212}8]: Put all creature cards from all graveyards onto the battlefield under your control.\"\nWhenever a creature deals damage to enchanted planeswalker, destroy that creature.",
            );
            let pw_enchanted = compile_planeswalker(
                &vocab,
                "Jace, Probe One",
                "Legendary Planeswalker \u{2014} Jace",
                "{2}{U}{U}",
                "5",
                "+1: Draw a card.",
            );
            let pw_other = compile_planeswalker(
                &vocab,
                "Ashiok, Probe Two",
                "Legendary Planeswalker \u{2014} Ashiok",
                "{1}{U}{B}",
                "5",
                "+1: Scry 1.",
            );
            let attacker1 = compile_card(
                &vocab,
                "Attacking Bear",
                "Creature \u{2014} Bear",
                Some("{1}{G}"),
                Some(("2", "2")),
                "",
            );
            let attacker2 = compile_card(
                &vocab,
                "Other Attacker",
                "Creature \u{2014} Goblin",
                Some("{1}{R}"),
                Some(("2", "2")),
                "",
            );

            // Start on Bob's PrecombatMain so Bob casts both planeswalkers (entering with printed
            // loyalty 5) and casts Liliana's Talent onto pw_enchanted, then advance to Alice's
            // combat and attack BOTH planeswalkers:
            // - attacker1 hits pw_enchanted -> destroyed by Liliana's Talent!
            // - attacker2 hits pw_other -> NOT destroyed!
            let cards = vec![
                SeedCard {
                    card: CardId(1),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: pw_enchanted,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: pw_other,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: talent,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: attacker1,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: attacker2,
                },
            ];

            let mut game = start_game(
                vocab,
                BOB,
                Step::PrecombatMain,
                cards,
                &[
                    (BOB, ManaType::Blue, 3),
                    (BOB, ManaType::Black, 3),
                    (BOB, ManaType::Colourless, 3),
                ],
            );

            // Bob casts both planeswalkers so they enter with printed 5 loyalty counters.
            let pw1_hand = object(&game, 1).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastUntargeted {
                    spell: pw1_hand,
                    payment: Some(pay_mana(&[(ManaType::Colourless, 2), (ManaType::Blue, 2)])),
                },
            )
            .into_state();
            game = resolve_stack(game);

            let pw2_hand = object(&game, 2).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastUntargeted {
                    spell: pw2_hand,
                    payment: Some(pay_mana(&[
                        (ManaType::Colourless, 1),
                        (ManaType::Blue, 1),
                        (ManaType::Black, 1),
                    ])),
                },
            )
            .into_state();
            game = resolve_stack(game);

            let pw1_id = object(&game, 1).id();
            let talent_id = object(&game, 3).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastPaid {
                    spell: talent_id,
                    target: TargetRef::Object(pw1_id),
                    payment: pay_mana(&[(ManaType::Black, 2)]),
                },
            )
            .into_state();
            game = resolve_stack(game);

            // Pass through Bob's turn into Alice's DeclareAttackers prompt.
            let mut reached_alice_attackers = false;
            for _ in 0..64 {
                if let Some(pending) = game.pending_decision() {
                    if matches!(pending.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                        if pending.chooser() == ALICE {
                            reached_alice_attackers = true;
                            break;
                        }
                        game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
                        continue;
                    }
                    if matches!(pending.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))) {
                        game = reply(&game, DecisionReply::DeclareBlockers(vec![]));
                        continue;
                    }
                    break;
                }
                game = pass(&game);
            }
            assert!(
                reached_alice_attackers,
                "failed to reach Alice's DeclareAttackers prompt"
            );

            let bear_id = object(&game, 4).id();
            let goblin_id = object(&game, 5).id();
            let pw1_id = object(&game, 1).id();
            let pw2_id = object(&game, 2).id();
            game = reply(
                &game,
                DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: bear_id,
                        defender: BOB,
                        defending_planeswalker: Some(pw1_id),
                    },
                    AttackDeclaration {
                        attacker: goblin_id,
                        defender: BOB,
                        defending_planeswalker: Some(pw2_id),
                    },
                ]),
            );

            // Advance through DeclareBlockers -> CombatDamage -> trigger resolution.
            for _ in 0..32 {
                if let Some(pending) = game.pending_decision() {
                    if matches!(pending.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))) {
                        game = reply(&game, DecisionReply::DeclareBlockers(vec![]));
                        continue;
                    }
                    break;
                }
                if game
                    .turn()
                    .is_some_and(|t| t.position().step == Step::PostcombatMain)
                {
                    break;
                }
                game = pass(&game);
            }

            assert_eq!(
                object(&game, 4).zone(),
                ObjectZone::Graveyard(ALICE),
                "Liliana's Talent must destroy the creature that dealt damage to the enchanted planeswalker"
            );
            assert_eq!(
                object(&game, 5).zone(),
                ObjectZone::Battlefield,
                "Creature dealing damage to a different (non-enchanted) planeswalker must survive"
            );
            assert_eq!(
                object(&game, 1).zone(),
                ObjectZone::Battlefield,
                "Enchanted planeswalker must remain on the battlefield, not be destroyed"
            );
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn attached_permanent_noncombat_damage_trigger_binds_damaging_source() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let ward_aura = compile_card(
                &vocab,
                "Noncombat Planeswalker Ward",
                "Enchantment \u{2014} Aura",
                Some("{B}{B}"),
                None,
                "Enchant planeswalker\nWhenever a creature deals noncombat damage to enchanted planeswalker, destroy that creature.",
            );
            let pw = compile_planeswalker(
                &vocab,
                "Jace, Noncombat Probe",
                "Legendary Planeswalker \u{2014} Jace",
                "{2}{U}{U}",
                "5",
                "+1: Draw a card.",
            );
            let pinger = compile_card(
                &vocab,
                "Goblin Pinger",
                "Creature \u{2014} Goblin",
                Some("{1}{R}"),
                Some(("1", "1")),
                "Haste\n{T}: This creature deals 1 damage to any target.",
            );
            let ping_ability_id = pinger.activated[0].id;

            let cards = vec![
                SeedCard {
                    card: CardId(1),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: pw,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: ward_aura,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: pinger,
                },
            ];

            let mut game = start_game(
                vocab,
                BOB,
                Step::PrecombatMain,
                cards,
                &[
                    (BOB, ManaType::Blue, 2),
                    (BOB, ManaType::Black, 2),
                    (BOB, ManaType::Colourless, 2),
                ],
            );

            // Bob casts the planeswalker and attaches the noncombat-damage ward Aura.
            let pw_hand = object(&game, 1).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastUntargeted {
                    spell: pw_hand,
                    payment: Some(pay_mana(&[(ManaType::Colourless, 2), (ManaType::Blue, 2)])),
                },
            )
            .into_state();
            game = resolve_stack(game);

            let pw_id = object(&game, 1).id();
            let aura_id = object(&game, 2).id();
            game = advance(
                &game,
                BOB,
                GameCommand::CastPaid {
                    spell: aura_id,
                    target: TargetRef::Object(pw_id),
                    payment: pay_mana(&[(ManaType::Black, 2)]),
                },
            )
            .into_state();
            game = resolve_stack(game);

            // Pass priority to Alice so Alice activates Goblin Pinger targeting Bob's enchanted PW.
            game = pass(&game);
            let pinger_id = object(&game, 3).id();
            let pw_id = object(&game, 1).id();
            game = advance(
                &game,
                ALICE,
                GameCommand::ActivateAbility {
                    source: pinger_id,
                    ability: ping_ability_id,
                    target: TargetRef::Object(pw_id),
                    payment: None,
                },
            )
            .into_state();
            game = resolve_stack(game);

            assert_eq!(
                object(&game, 3).zone(),
                ObjectZone::Graveyard(ALICE),
                "DealsNoncombatDamage with AttachedPermanent must bind and destroy the pinging creature"
            );
            assert_eq!(
                object(&game, 1).zone(),
                ObjectZone::Battlefield,
                "Enchanted planeswalker must remain on the battlefield"
            );
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn catalog_support_closes_ub_creature_subtypes_on_base_vocab() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let base_vocab = CreatureTypeVocabulary::new(
                "cr-20260925-minimal".into(),
                [9u8; 32],
                vec!["Human".into(), "Warrior".into()],
            )
            .expect("base vocab");

            let borg_card = serde_json::json!({
                "object": "card",
                "id": "ub-1",
                "oracle_id": "11111111-1111-4111-8111-111111111111",
                "name": "Borg Cube Probe",
                "layout": "normal",
                "type_line": "Artifact Creature \u{2014} Borg Officer",
                "mana_cost": "{3}{U}{B}",
                "power": "4",
                "toughness": "4",
                "oracle_text": "When this creature enters, assimilate target creature.",
                "legalities": { "commander": "legal", "legacy": "legal", "vintage": "legal" }
            });
            let klingon_card = serde_json::json!({
                "object": "card",
                "id": "ub-2",
                "oracle_id": "22222222-2222-4222-8222-222222222222",
                "name": "Jem'Hadar Vanguard Probe",
                "layout": "normal",
                "type_line": "Creature \u{2014} Jem'Hadar Klingon",
                "mana_cost": "{2}{R}",
                "power": "3",
                "toughness": "2",
                "oracle_text": "When this creature enters, create a 1/1 white Vulcan creature token. Other Klingon creatures you control get +1/+0.",
                "legalities": { "commander": "legal", "legacy": "legal", "vintage": "legal" }
            });

            let meta = BulkMetadata {
                object: "bulk_data".into(),
                id: "27bf3214-1271-490b-bdfe-c0be6c23d02e".into(),
                kind: "oracle_cards".into(),
                updated_at: "2026-12-11T00:00:00Z".into(),
                jsonl_download_uri:
                    "https://data.scryfall.io/oracle-cards/oracle-cards-fixture.jsonl.gz".into(),
                compressed_size: 256,
            };
            let inv = inventory(
                Cursor::new(format!("{borg_card}\n{klingon_card}")),
                meta,
                "c".repeat(64),
            )
            .expect("inventory");

            let (report, _, _) =
                evaluate_catalog_support(&inv, &base_vocab, None, None).expect("support report");
            assert_eq!(report.ordinary_base_formats.required_records, 2);
            assert_eq!(report.ordinary_base_formats.stage1_ast_parsed, 2);
            assert_eq!(
                report.ordinary_base_formats.stage2_engine_bound, 2,
                "UB creature subtypes must compile in Stage 2 even against a base CR-20260925 vocabulary: {:?}",
                report.ordinary_base_formats.top_blockers
            );
            assert_eq!(report.creature_vocabulary_id, base_vocab.id());
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn reversible_card_omen_resolves_canonical_with_absent_root_oracle_id() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let vocab = test_vocab();
            let canonical_omen = serde_json::json!({
                "object": "card",
                "id": "tdm-marang-canonical",
                "oracle_id": "099b8d2c-b482-48dd-b6bc-dedf546d66c5",
                "name": "Marang River Regent // Coil and Catch",
                "layout": "adventure",
                "card_faces": [
                    {
                        "name": "Marang River Regent",
                        "type_line": "Creature \u{2014} Dragon",
                        "mana_cost": "{4}{U}{U}",
                        "power": "6",
                        "toughness": "7",
                        "oracle_text": "Flying\nWhen this creature enters, return up to two other target nonland permanents to their owners' hands."
                    },
                    {
                        "name": "Coil and Catch",
                        "type_line": "Instant \u{2014} Omen",
                        "mana_cost": "{3}{U}",
                        "oracle_text": "Draw three cards, then discard a card. (Then shuffle this card into its owner's library.)"
                    }
                ],
                "legalities": { "standard": "legal", "commander": "legal" }
            });
            let meta = BulkMetadata {
                object: "bulk_data".into(),
                id: "27bf3214-1271-490b-bdfe-c0be6c23d02e".into(),
                kind: "oracle_cards".into(),
                updated_at: "2026-12-11T00:00:00Z".into(),
                jsonl_download_uri:
                    "https://data.scryfall.io/oracle-cards/oracle-cards-fixture.jsonl.gz".into(),
                compressed_size: 256,
            };
            let inv = inventory(
                Cursor::new(format!("{canonical_omen}")),
                meta,
                "d".repeat(64),
            )
            .expect("inventory");

            let reversible_clobbered = InventoryCard {
                scryfall_id: "tdm-marang-reversible".into(),
                oracle_id: None,
                name: "Marang River Regent // Coil and Catch // Marang River Regent".into(),
                layout: "reversible_card".into(),
                faces: vec![
                    CatalogFace {
                        name: "Marang River Regent".into(),
                        type_line: Some("Creature \u{2014} Dragon".into()),
                        oracle_text: Some(
                            "Flying\nWhen this creature enters, return up to two other target nonland permanents to their owners' hands."
                                .into(),
                        ),
                        mana_cost: Some("{4}{U}{U}".into()),
                        power: Some("6".into()),
                        toughness: Some("7".into()),
                        color_indicator: None,
                    },
                    CatalogFace {
                        name: "Coil and Catch".into(),
                        type_line: Some("Instant \u{2014} Omen".into()),
                        oracle_text: Some(
                            "Flying\nWhen this creature enters, return up to two other target nonland permanents to their owners' hands."
                                .into(),
                        ),
                        mana_cost: Some("{3}{U}".into()),
                        power: Some("6".into()),
                        toughness: Some("7".into()),
                        color_indicator: None,
                    },
                ],
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "phase1-test",
            };

            assert!(
                matches!(
                    compile_v2_with_inventory(&reversible_clobbered, None, &vocab, true),
                    Err(spellwake_card_programs::v2_lowering::LoweringError::InvalidMetadata(
                        "v2:meta:reversible-adventure-missing-canonical"
                    ))
                ),
                "clobbered reversible_card Omen must fail closed without canonical inventory"
            );

            // Even with identical vanilla (empty) oracle text on both faces, a reversible Adventure
            // without a canonical printing must structurally fail closed instead of compiling an
            // empty spell face.
            let mut empty_clobbered = reversible_clobbered.clone();
            empty_clobbered.faces[0].oracle_text = Some(String::new());
            empty_clobbered.faces[1].oracle_text = Some(String::new());
            assert!(
                matches!(
                    compile_v2_with_inventory(&empty_clobbered, None, &vocab, true),
                    Err(spellwake_card_programs::v2_lowering::LoweringError::InvalidMetadata(
                        "v2:meta:reversible-adventure-missing-canonical"
                    ))
                ),
                "duplicated empty reversible_card Omen must also fail closed without canonical inventory"
            );

            let prog =
                compile_v2_with_inventory(&reversible_clobbered, Some(&inv), &vocab, true)
                    .expect("reversible_card Omen with canonical inventory must compile");
            prog.validate(&vocab).expect("valid program");
            assert!(prog.adventure.is_some(), "Omen spell face must be present");
        })
        .unwrap();
    handle.join().unwrap();
}
