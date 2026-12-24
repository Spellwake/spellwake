//! Selection and payment must be reachable together through a single quote.
use super::*;
use crate::player_wire::PlayerObjectCostKind as Kind;
use spellwake_engine::{
    activated::ExtraActivationCost as Cost,
    program::{ObjectFilter, ResolvingPlayer, ValueExpr, ValueZone},
};

fn elf() -> Program {
    compile(vec![face(
        "Test Elf",
        "Creature — Elf",
        "{1}",
        "",
        Some(("3", "3")),
    )])
}

fn handle(scope: &NativeScope<'_>, game: &GameState, id: u64) -> PlayerHandle {
    scope
        .handle_of_object(
            game.execution()
                .window()
                .cards()
                .current_identity(CardId(id))
                .unwrap(),
        )
        .unwrap()
}

fn finish_payment(pending: &GameState, display: &TestDisplay) -> GameState {
    let mut scope = scope_for(pending, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(pending), display)
        .unwrap();
    if view.snapshot().decisions.is_empty() {
        pending.clone()
    } else {
        order_sacrifices(pending, display)
    }
}

fn zone(game: &GameState, id: u64) -> ObjectZone {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(id)).unwrap())
        .unwrap()
        .zone()
}

#[test]
fn sacrifice_and_optional_target_can_be_different_identical_or_absent() {
    check_optional_sacrifice(0);
}

#[test]
fn per_target_surcharge_includes_a_selected_cost_origin() {
    check_optional_sacrifice(2);
}

fn check_optional_sacrifice(tax: u16) {
    use spellwake_engine::{
        activated::ExtraLifeCost,
        characteristics::{
            AdditionalCostScale, SpellCostModifier, StaticAbilityId, StaticContinuousAbility,
        },
    };
    let mut modifier = Program::artifact(None, vec![]);
    if tax > 0 {
        modifier.continuous = Some(Box::new(StaticContinuousAbility::CostModifier {
            id: StaticAbilityId(11),
            modifier: SpellCostModifier::AdditionalExtraCost {
                filter: Box::new(ObjectFilter::any()),
                cost: Box::new(Cost::PayLife(ExtraLifeCost::Fixed(tax))),
                is_activation: true,
                mana_abilities_only: false,
                self_only: false,
                scale: AdditionalCostScale::PerTarget,
            },
        }));
    }
    let source = compile(vec![face(
        "Yawgmoth, Thran Physician",
        "Legendary Creature — Human Cleric",
        "{2}{B}{B}",
        "Protection from Humans\nPay 1 life, Sacrifice another creature: Put a -1/-1 counter on up to one target creature and draw a card.\n{B}{B}, Discard a card: Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)",
        Some(("2", "4")),
    )]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, source),
            seed_card(2, SEAT_A, board, elf()),
            seed_card(3, SEAT_A, board, elf()),
            seed_card(
                4,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                elf(),
            ),
            seed_card(5, SEAT_A, ObjectDestination::LibraryTop, elf()),
            seed_card(6, SEAT_A, board, modifier),
            seed_card(7, SEAT_A, ObjectDestination::Hand, elf()),
        ],
        &[],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let target = |id| PlayerTarget::Object { handle: h(id) };
    let source = view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap();
    let unfunded = source
        .abilities
        .iter()
        .find(|a| {
            a.oracle_text
                .as_ref()
                .is_some_and(|s| s.contains("Discard a card"))
        })
        .expect("printed discard");
    assert_eq!(
        unfunded.can_activate,
        Some(false),
        "proven unpaid sibling must not open the picker"
    );
    let ab = source
        .abilities
        .iter()
        .find(|a| {
            a.oracle_text
                .as_ref()
                .is_some_and(|s| s.contains("Pay 1 life"))
        })
        .expect("printed sacrifice");
    for cost in [2, 3] {
        for pick in [None, Some(1), Some(2), Some(3), Some(4)] {
            let command = PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ab.handle.clone(),
                objects: vec![h(cost)],
                target: pick.map(target),
                payment: None,
            };
            let result = propose_single(&scope, &command);
            // Protection from Humans excludes the source as a target.
            if pick == Some(1) {
                assert!(result.is_err());
                continue;
            }
            let accepted = result.unwrap_or_else(|_| panic!("cost {cost}, target {pick:?}"));
            let stack = accepted.candidate().state();
            assert_eq!(
                stack.execution().life_total(SEAT_A).unwrap().clone(),
                (19i64 - if pick.is_some() { i64::from(tax) } else { 0 }).into()
            );
            assert_eq!(zone(stack, cost), ObjectZone::Graveyard(SEAT_A));
            let done = resolve(stack);
            assert_eq!(
                zone(&done, 5),
                if pick == Some(cost) {
                    ObjectZone::Library(SEAT_A)
                } else {
                    ObjectZone::Hand(SEAT_A)
                },
                "cost {cost}, target {pick:?}"
            );
            if let Some(id) = pick
                && id != cost
            {
                let object = done
                    .execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap();
                assert_eq!(
                    done.execution()
                        .counters_of_kind(object, spellwake_engine::effects::CounterKind::MinusOne),
                    1.into()
                );
            }
        }
    }
    let [step] = ab.object_cost_steps.as_slice() else {
        panic!("missing sacrifice step")
    };
    assert!(step.kind == Kind::Sacrifice);
    assert_eq!(step.count, 1);
    assert_eq!(step.candidates.len(), 2);
    assert!(
        [2, 3]
            .into_iter()
            .all(|id| step.candidates.contains(&h(id)))
    );
    let [slot] = ab.activation.as_ref().unwrap().slots.as_deref().unwrap() else {
        panic!("one optional target")
    };
    assert_eq!(slot.minimum, Some(0));
    assert_eq!(slot.targets.len(), 3);
    assert!(
        [2, 3, 4]
            .into_iter()
            .all(|id| slot.targets.contains(&target(id)))
    );
}

#[test]
fn dynamic_object_price_is_bound_before_the_first_payment() {
    use std::num::NonZeroU8;
    let mut source = compile(vec![face(
        "Test Fountain",
        "Artifact",
        "{1}",
        "{T}: Draw a card.",
        None,
    )]);
    let ab = source.activated[0].id;
    source.activation_tables.extra_costs.insert(
        ab,
        vec![
            Cost::DiscardCards {
                count: NonZeroU8::new(1),
                filter: ObjectFilter::any(),
                distinct_names: false,
                whole_hand: false,
                random: false,
            },
            Cost::SacrificePermanent {
                count: None,
                filter: ObjectFilter::creature(),
                distinct_names: false,
                count_expr: Some(Box::new(ValueExpr::Count {
                    zone: ValueZone::Hand(ResolvingPlayer::Controller),
                    filter: Box::new(ObjectFilter::any()),
                    controller_scope: None,
                })),
            },
        ],
    );
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, source),
            seed_card(2, SEAT_A, ObjectDestination::Hand, elf()),
            seed_card(3, SEAT_A, ObjectDestination::Hand, elf()),
            seed_card(4, SEAT_A, board, elf()),
            seed_card(5, SEAT_A, board, elf()),
            seed_card(6, SEAT_A, board, elf()),
            seed_card(7, SEAT_A, ObjectDestination::LibraryTop, elf()),
        ],
        &[],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let ab = &view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities[0];
    let submit = |ids: &[u64]| {
        propose_single(
            &scope,
            &PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ab.handle.clone(),
                objects: ids.iter().copied().map(h).collect(),
                target: None,
                payment: None,
            },
        )
    };
    let precommit = submit(&[3, 6, 4]);
    let reduced = submit(&[3, 6]);
    assert_eq!(
        (precommit.is_ok(), reduced.is_ok()),
        (true, false),
        "two cards in hand at announcement, one after discard"
    );
    let [discard, sacrifice] = ab.object_cost_steps.as_slice() else {
        panic!("expected quoted compound price")
    };
    assert!(discard.kind == Kind::Discard && sacrifice.kind == Kind::Sacrifice);
    assert_eq!((discard.count, sacrifice.count), (1, 2));
    let accepted = precommit.unwrap();
    let stack = &finish_payment(accepted.candidate().state(), &display);
    assert_eq!(zone(stack, 2), ObjectZone::Hand(SEAT_A));
    assert_eq!(zone(stack, 5), ObjectZone::Battlefield);
    for id in [3, 4, 6] {
        assert_eq!(zone(stack, id), ObjectZone::Graveyard(SEAT_A));
    }
    assert_eq!(zone(&resolve(stack), 7), ObjectZone::Hand(SEAT_A));
}

#[test]
fn graveyard_exile_price_includes_late_pairs_and_excludes_opponents() {
    let source = compile(vec![face(
        "Bearscape",
        "Enchantment",
        "{1}{G}{G}",
        "{1}{G}, Exile two cards from your graveyard: Create a 2/2 green Bear creature token.",
        None,
    )]);
    let mut cards = vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            source,
        ),
        seed_card(2, SEAT_B, ObjectDestination::Graveyard, elf()),
    ];
    let body = elf();
    cards.extend(
        (3..=12).map(|id| seed_card(id, SEAT_A, ObjectDestination::Graveyard, body.clone())),
    );
    let (game, display) = fixture(cards, &[(ManaType::Green, 2)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let ab = &view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities[0];
    let [step] = ab.object_cost_steps.as_slice() else {
        panic!("one exile step")
    };
    assert!(step.kind == Kind::Exile);
    assert_eq!(step.count, 2);
    assert_eq!(step.candidates.len(), 10);
    assert!((3..=12).all(|id| step.candidates.contains(&h(id))));
    let submit = |a, b| {
        propose_single(
            &scope,
            &PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ab.handle.clone(),
                objects: vec![h(a), h(b)],
                target: None,
                payment: ab.activation.as_ref().unwrap().payment.clone(),
            },
        )
    };
    assert!(submit(2, 12).is_err());
    let accepted = submit(12, 11).unwrap();
    let stack = accepted.candidate().state();
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Green), 0.into());
    for id in [11, 12] {
        assert_eq!(zone(stack, id), ObjectZone::Exile);
    }
    assert!(
        resolve(stack)
            .execution()
            .window()
            .cards()
            .iter()
            .any(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
    );
}

#[test]
fn battlefield_surcharge_contributes_one_sacrifice_per_printed_pip() {
    let surcharge = compile(vec![face(
        "Drought",
        "Enchantment",
        "{2}{W}{W}",
        "At the beginning of your upkeep, sacrifice this enchantment unless you pay {W}{W}.\nSpells cost an additional \"Sacrifice a Swamp\" to cast for each black mana symbol in their mana costs.\nActivated abilities cost an additional \"Sacrifice a Swamp\" to activate for each black mana symbol in their activation costs.",
        None,
    )]);
    let source = compile(vec![face(
        "Black Engine",
        "Artifact",
        "{1}",
        "{B}{B}: You gain 3 life.",
        None,
    )]);
    let mut swamp = face("Swamp", "Basic Land — Swamp", "", "{T}: Add {B}.", None);
    swamp.mana_cost = None;
    let land = compile(vec![swamp]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, source),
            seed_card(
                2,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                surcharge,
            ),
            seed_card(3, SEAT_A, board, land.clone()),
            seed_card(4, SEAT_A, board, land.clone()),
            seed_card(5, SEAT_A, board, land),
        ],
        &[(ManaType::Black, 2)],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let ab = &view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities[0];
    assert_eq!(
        ab.object_cost_steps.iter().map(|s| s.count).sum::<u16>(),
        2,
        "one payment per printed black pip"
    );
    assert!(
        ab.object_cost_steps
            .iter()
            .all(|s| s.kind == Kind::Sacrifice && s.candidates.len() == 3)
    );
    let submit = |ids: &[u64]| {
        propose_single(
            &scope,
            &PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ab.handle.clone(),
                objects: ids.iter().copied().map(h).collect(),
                target: None,
                payment: ab.activation.as_ref().unwrap().payment.clone(),
            },
        )
    };
    assert!(submit(&[4]).is_err());
    let accepted = submit(&[4, 5]).unwrap();
    let stack = accepted.candidate().state();
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Black), 0.into());
    assert_eq!(zone(stack, 3), ObjectZone::Battlefield);
    for id in [4, 5] {
        assert_eq!(zone(stack, id), ObjectZone::Graveyard(SEAT_A));
    }
    assert_eq!(
        resolve(stack)
            .execution()
            .life_total(SEAT_A)
            .unwrap()
            .clone(),
        23.into()
    );
}

#[test]
fn cost_only_prohibition_excludes_first_or_last_candidate_without_losing_a_legal_pair() {
    use spellwake_engine::characteristics::{StaticAbilityId, StaticContinuousAbility};
    let mut source = compile(vec![face(
        "Test Shrine",
        "Artifact",
        "{1}",
        "{T}: You gain 1 life.",
        None,
    )]);
    source.continuous = Some(Box::new(
        StaticContinuousAbility::CostSacrificeRestriction {
            id: StaticAbilityId(42),
            filter: Box::new(ObjectFilter::artifact()),
            except_mana: true,
        },
    ));
    source.activation_tables.extra_costs.insert(
        source.activated[0].id,
        vec![Cost::SacrificePermanent {
            count: std::num::NonZeroU8::new(2),
            filter: ObjectFilter::creature(),
            distinct_names: false,
            count_expr: None,
        }],
    );
    let protected = compile(vec![face(
        "Protected Elf",
        "Artifact Creature — Elf",
        "{1}",
        "",
        Some(("1", "1")),
    )]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    for forbidden in [2, 4] {
        let mut cards = vec![seed_card(1, SEAT_A, board, source.clone())];
        cards.extend((2..=4).map(|id| {
            seed_card(
                id,
                SEAT_A,
                board,
                if id == forbidden {
                    protected.clone()
                } else {
                    elf()
                },
            )
        }));
        let (game, display) = fixture(cards, &[], SEAT_A);
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let h = |id| handle(&scope, &game, id);
        let ab = &view
            .snapshot()
            .visible_objects
            .iter()
            .find(|o| o.handle == h(1))
            .unwrap()
            .abilities[0];
        let [step] = ab.object_cost_steps.as_slice() else {
            panic!("missing legal sacrifice pair")
        };
        assert_eq!(step.count, 2);
        assert_eq!(step.candidates.len(), 2);
        assert!(!step.candidates.contains(&h(forbidden)));
        let submit = |objects| {
            propose_single(
                &scope,
                &PlayerAction::ActivateWithCostObjects {
                    source: h(1),
                    ability: ab.handle.clone(),
                    objects,
                    target: None,
                    payment: None,
                },
            )
        };
        assert!(submit(vec![h(forbidden), h(3)]).is_err());
        for objects in [
            step.candidates.clone(),
            step.candidates.iter().rev().cloned().collect(),
        ] {
            let accepted = submit(objects).unwrap();
            let stack = &finish_payment(accepted.candidate().state(), &display);
            for id in 2..=4 {
                assert_eq!(
                    zone(stack, id),
                    if id == forbidden {
                        ObjectZone::Battlefield
                    } else {
                        ObjectZone::Graveyard(SEAT_A)
                    }
                );
            }
            assert_eq!(
                resolve(stack)
                    .execution()
                    .life_total(SEAT_A)
                    .unwrap()
                    .clone(),
                21.into()
            );
        }
    }
}

#[test]
fn team_controller_and_state_filters_agree_on_quote_and_payment() {
    use spellwake_engine::{
        activated::ExtraLifeCost,
        characteristics::{
            AdditionalCostScale, SpellCostModifier, StaticAbilityId, StaticContinuousAbility,
        },
        variants::{TableVariant, TeamId},
    };
    let [actor, ally, foe, other] = [SeatId(0), SeatId(1), SeatId(2), SeatId(3)];
    let engine = compile(vec![face(
        "Test Engine",
        "Artifact",
        "{1}",
        "{T}: You gain 1 life.",
        None,
    )]);
    let ability = engine.activated[0].id;
    let f = ObjectFilter::artifact();
    for (owner, filter, own_only, expected) in [
        (actor, f.controlled(), false, true),
        (ally, f.controlled(), false, false),
        (ally, f.opposing(), false, false),
        (foe, f.opposing(), false, true),
        (ally, f.your_team(), false, true),
        (foe, f.your_team(), false, false),
        (actor, f.not_controlled(), false, false),
        (ally, f.not_controlled(), false, true),
        (foe, f.tapped(), false, false),
        (foe, f.untapped(), false, true),
        (actor, f, true, true),
        (ally, f, true, false),
    ] {
        let rule = StaticContinuousAbility::CostModifier {
            id: StaticAbilityId(11),
            modifier: SpellCostModifier::AdditionalExtraCost {
                filter: Box::new(filter),
                cost: Box::new(Cost::PayLife(ExtraLifeCost::Fixed(2))),
                is_activation: true,
                mana_abilities_only: false,
                self_only: own_only,
                scale: AdditionalCostScale::Fixed,
            },
        };
        let mut source = engine.clone();
        let mut modifier = Program::artifact(None, vec![]);
        if own_only && owner == actor {
            source.continuous = Some(Box::new(rule));
        } else {
            modifier.continuous = Some(Box::new(rule));
        }
        let mut seed = GameSeed::with_uniform_life(
            vec![actor, ally, foe, other],
            actor,
            vec![
                seed_card(
                    1,
                    actor,
                    ObjectDestination::Battlefield { controller: actor },
                    source,
                ),
                seed_card(
                    2,
                    owner,
                    ObjectDestination::Battlefield { controller: owner },
                    modifier,
                ),
            ],
            vec![CardId(1), CardId(2)],
            vec![],
            30.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab(),
            Arc::new(NameRules::literal_names()),
        );
        seed.table_variant = TableVariant::TwoHeadedGiant;
        seed.seat_teams = BTreeMap::from([
            (actor, TeamId(0)),
            (ally, TeamId(0)),
            (foe, TeamId(1)),
            (other, TeamId(1)),
        ]);
        let game = GameState::initialize_scheduled(
            GameId(78),
            test_context(&vocab()),
            seed,
            spellwake_engine::turn::TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .unwrap()
        .into_state();
        let effects = game.execution();
        let evaluated = effects.evaluated_characteristics_shared().unwrap();
        let source = effects
            .window()
            .cards()
            .current_identity(CardId(1))
            .unwrap();
        let view = evaluated.get(source).unwrap();
        let quote = effects
            .activation_extra_costs(
                actor,
                &evaluated,
                view,
                &view.printed_text.activated[0],
                0,
                vec![],
            )
            .unwrap();
        assert_eq!(
            quote.len(),
            usize::from(expected),
            "owner {owner:?}, filter {filter:?}, self only {own_only}"
        );
        let stack = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command: GameCommand::ActivateUntargetedAbility {
                    source,
                    ability,
                    payment: None,
                },
            })
            .unwrap()
            .into_state();
        for seat in [actor, ally] {
            assert_eq!(
                stack.execution().life_total(seat).unwrap().clone(),
                if expected { 28.into() } else { 30.into() }
            );
        }
    }
}

#[test]
fn only_proven_unfunded_costs_disable_manual_selection() {
    let program = compile(vec![face(
        "Test Monument",
        "Artifact",
        "{1}",
        "{B}{B}, Discard a card: You gain 1 life.",
        None,
    )]);
    for (size, available, expected) in [
        (1, 0, Some(false)),
        (2, 2, Some(true)),
        (17, 0, Some(false)),
        (33, 2, Some(true)),
    ] {
        let mut cards = vec![seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            program.clone(),
        )];
        cards.extend((2..size + 2).map(|id| seed_card(id, SEAT_A, ObjectDestination::Hand, elf())));
        let mana = if available == 0 {
            vec![]
        } else {
            vec![(ManaType::Black, available)]
        };
        let (game, display) = fixture(cards, &mana, SEAT_A);
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let h = |id| handle(&scope, &game, id);
        let ab = &view
            .snapshot()
            .visible_objects
            .iter()
            .find(|o| o.handle == h(1))
            .unwrap()
            .abilities[0];
        assert_eq!(
            ab.can_activate, expected,
            "hand {size}, floating {available}"
        );
        assert_eq!(ab.activation.is_some(), available == 2);
        if available == 2 {
            let accepted = propose_single(
                &scope,
                &PlayerAction::ActivateWithCostObjects {
                    source: h(1),
                    ability: ab.handle.clone(),
                    objects: vec![h(3)],
                    target: None,
                    payment: ab.activation.as_ref().unwrap().payment.clone(),
                },
            )
            .unwrap();
            let stack = accepted.candidate().state();
            assert_eq!(zone(stack, 3), ObjectZone::Graveyard(SEAT_A));
            assert_eq!(stack.execution().mana(SEAT_A, ManaType::Black), 0.into());
            assert_eq!(
                resolve(stack)
                    .execution()
                    .life_total(SEAT_A)
                    .unwrap()
                    .clone(),
                21.into()
            );
        }
    }
}

#[test]
fn optional_target_has_no_sacrifice_until_a_target_is_named() {
    use spellwake_engine::characteristics::{
        AdditionalCostScale, SpellCostModifier, StaticAbilityId, StaticContinuousAbility,
    };
    let source = compile(vec![face(
        "Test Relic",
        "Artifact",
        "{1}",
        "{T}: Put a -1/-1 counter on up to one target creature and draw a card.",
        None,
    )]);
    let mut modifier = Program::artifact(None, vec![]);
    modifier.continuous = Some(Box::new(StaticContinuousAbility::CostModifier {
        id: StaticAbilityId(41),
        modifier: SpellCostModifier::AdditionalExtraCost {
            filter: Box::new(ObjectFilter::artifact()),
            cost: Box::new(Cost::SacrificePermanent {
                filter: ObjectFilter::creature(),
                count: std::num::NonZeroU8::new(1),
                count_expr: None,
                distinct_names: false,
            }),
            is_activation: true,
            mana_abilities_only: false,
            self_only: false,
            scale: AdditionalCostScale::PerTarget,
        },
    }));
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, source),
            seed_card(2, SEAT_A, board, modifier),
            seed_card(3, SEAT_A, board, elf()),
            seed_card(4, SEAT_A, board, elf()),
            seed_card(
                5,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                elf(),
            ),
            seed_card(6, SEAT_A, ObjectDestination::LibraryTop, elf()),
        ],
        &[],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let target = |id| PlayerTarget::Object { handle: h(id) };
    let ab = &view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities[0];
    let no_payment = |targets| {
        propose_single(
            &scope,
            &PlayerAction::ActivatePermanentTargets {
                source: h(1),
                ability: ab.handle.clone(),
                targets,
                slot_targets: vec![],
                payment: None,
            },
        )
    };
    let pay = |cost, pick| {
        propose_single(
            &scope,
            &PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ab.handle.clone(),
                objects: vec![h(cost)],
                target: pick,
                payment: None,
            },
        )
    };
    let empty = no_payment(vec![]).unwrap();
    let done = resolve(empty.candidate().state());
    for id in 3..=5 {
        assert_eq!(zone(&done, id), ObjectZone::Battlefield);
    }
    assert_eq!(zone(&done, 6), ObjectZone::Hand(SEAT_A));
    for pick in 3..=5 {
        assert!(no_payment(vec![target(pick)]).is_err());
        assert!(pay(5, Some(target(pick))).is_err());
        for cost in [3, 4] {
            let accepted = pay(cost, Some(target(pick))).unwrap();
            let stack = accepted.candidate().state();
            assert_eq!(zone(stack, cost), ObjectZone::Graveyard(SEAT_A));
            let done = resolve(stack);
            assert_eq!(
                zone(&done, 6),
                if cost == pick {
                    ObjectZone::Library(SEAT_A)
                } else {
                    ObjectZone::Hand(SEAT_A)
                }
            );
            if cost != pick {
                let id = done
                    .execution()
                    .window()
                    .cards()
                    .current_identity(CardId(pick))
                    .unwrap();
                assert_eq!(
                    done.execution()
                        .counters_of_kind(id, spellwake_engine::effects::CounterKind::MinusOne),
                    1.into()
                );
            }
        }
    }
    assert!(pay(3, None).is_err());
    assert!(ab.object_cost_on_target);
    let [step] = ab.object_cost_steps.as_slice() else {
        panic!("one sacrifice")
    };
    assert_eq!(step.count, 1);
    assert_eq!(step.candidates.len(), 2);
    assert!([3, 4].iter().all(|id| step.candidates.contains(&h(*id))));
    let [slot] = ab.activation.as_ref().unwrap().slots.as_deref().unwrap() else {
        panic!("one target group")
    };
    assert_eq!(slot.minimum, Some(0));
    assert_eq!(slot.targets.len(), 3);
    assert!((3..=5).all(|id| slot.targets.contains(&target(id))));
}

#[test]
fn independent_activation_preserves_late_objects_and_rejects_duplicate_targets() {
    let source = compile(vec![face(
        "Testing Grounds",
        "Artifact",
        "{1}",
        "{1}, {T}: Destroy two target creatures.",
        None,
    )]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let mut cards = vec![seed_card(1, SEAT_A, board, source)];
    let creature = elf();
    for id in 2..=34 {
        cards.push(seed_card(id, SEAT_A, board, creature.clone()));
    }
    let (game, display) = fixture(cards, &[(ManaType::Green, 1)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let ab = &view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities[0];
    let quote = ab.activation.as_ref().unwrap();
    let slots = quote
        .slots
        .as_ref()
        .expect("an independent group, not sampled plans");
    assert!(quote.target_plans.is_empty());
    assert_eq!(slots.len(), 2);
    assert!(
        slots
            .iter()
            .all(|slot| slot.group == Some(0) && slot.targets.len() == 33)
    );
    let snapshot = view.snapshot();
    if let Some(path) = std::env::var_os("SPELLWAKE_ACTIVATION_GROUP_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(snapshot).unwrap()).unwrap();
    }
    let action = |ids: &[u64], payment| PlayerAction::ActivatePermanentTargets {
        source: h(1),
        ability: ab.handle.clone(),
        targets: ids
            .iter()
            .map(|&id| PlayerTarget::Object { handle: h(id) })
            .collect(),
        slot_targets: vec![],
        payment,
    };
    let activate = |ids: &[u64]| propose_single(&scope, &action(ids, quote.payment.clone()));
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    let (prompt, _) =
        crate::ai_runtime::compact::compact_prompt_with_affordances(snapshot, &aff, &[], None)
            .unwrap();
    assert!(prompt.contains("\"activate-permanent-targets\":"));
    for ids in [[34, 29], [34, 34], [1, 34]] {
        let cmd = PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: snapshot.basis.clone(),
            action: action(&ids, None),
        };
        let AiActionPlan::Single(result) =
            crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                AiActionPlan::Single(Box::new(cmd)),
                snapshot,
                &aff,
                &snapshot.basis,
            )
            .0
        else {
            panic!("floating mana")
        };
        let legal = ids == [34, 29];
        assert_eq!(propose_single(&scope, &result.action).is_ok(), legal);
        assert!(result.action == action(&ids, if legal { quote.payment.clone() } else { None }));
    }
    assert!(activate(&[34]).is_err());
    assert!(activate(&[34, 34]).is_err());
    assert!(activate(&[1, 34]).is_err());
    let accepted = activate(&[34, 29]).unwrap();
    let result = resolve(accepted.candidate().state());
    assert_eq!(result.execution().mana(SEAT_A, ManaType::Green), 0.into());
    for id in 2..=34 {
        assert_eq!(
            zone(&result, id),
            if matches!(id, 29 | 34) {
                ObjectZone::Graveyard(SEAT_A)
            } else {
                ObjectZone::Battlefield
            }
        );
    }
}

#[test]
fn tap_cost_uses_the_last_pair_beyond_early_distractors() {
    let mut source = compile(vec![face(
        "Test Fountain",
        "Artifact",
        "{1}",
        "{T}: Draw a card.",
        None,
    )]);
    source.activation_tables.extra_costs.insert(
        source.activated[0].id,
        vec![Cost::TapPermanent {
            filter: ObjectFilter::creature(),
            count: std::num::NonZeroU8::new(2),
            exclude_source: true,
            min_total_power: None,
        }],
    );
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let mut cards = vec![seed_card(1, SEAT_A, board, source)];
    let inert = compile(vec![face("Test Stone", "Artifact", "{1}", "", None)]);
    cards.extend((2..=34).map(|id| seed_card(id, SEAT_A, board, inert.clone())));
    let unit = elf();
    cards.extend((35..=37).map(|id| seed_card(id, SEAT_A, board, unit.clone())));
    cards.push(seed_card(
        38,
        SEAT_B,
        ObjectDestination::Battlefield { controller: SEAT_B },
        unit,
    ));
    let (game, display) = fixture(cards, &[], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let h = |id| handle(&scope, &game, id);
    let ability = &view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities[0];
    assert_eq!(ability.can_activate, Some(true));
    let [step] = &ability.object_cost_steps[..] else {
        panic!("expected one tap group")
    };
    assert!(step.kind == Kind::Tap);
    assert_eq!(step.count, 2);
    assert_eq!(step.candidates.len(), 3);
    assert!((35..=37).all(|id| step.candidates.contains(&h(id))));
    let submit = |picks: &[u64]| {
        propose_single(
            &scope,
            &PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ability.handle.clone(),
                payment: None,
                target: None,
                objects: picks.iter().copied().map(h).collect(),
            },
        )
    };
    for invalid in [&[35, 35][..], &[35, 38], &[36], &[34, 36]] {
        assert!(submit(invalid).is_err());
    }
    let paid = submit(&[37, 36]).unwrap();
    for (state, expected) in [(&game, false), (paid.candidate().state(), true)] {
        let cards = state.execution().window().cards();
        for id in [1, 35, 36, 37, 38] {
            let current = cards.current_identity(CardId(id)).unwrap();
            assert_eq!(
                cards.get(current).unwrap().tapped(),
                Some(expected && matches!(id, 1 | 36 | 37))
            );
        }
    }
}
