use super::*;
use crate::player_wire::PlayerObjectCostKind;
use spellwake_engine::{
    activated::{ActivationRestriction, ExtraActivationCost},
    characteristics::{
        ControllerSelector, PermanentSelector, StaticAbilityId, StaticContinuousAbility,
        StaticPart, StaticParts,
    },
    mana::{HybridAlternative, HybridSymbol},
    program::ObjectFilter,
};
use std::num::NonZeroU8;

#[test]
fn granted_activation_permissions_distinguish_an_ally_from_an_opponent() {
    use spellwake_engine::variants::{TableVariant, TeamId};
    let seats = [SeatId(0), SeatId(1), SeatId(2), SeatId(3)];
    let [actor, ally, foe, other] = seats;
    let mut granted = compile(vec![face(
        "Test Font",
        "Artifact",
        "{1}",
        "{T}: You gain 1 life.",
        None,
    )])
    .activated
    .remove(0);
    granted.id = ActivatedAbilityId(0);
    let tests = [
        (1, actor, ActivationRestriction::OnlyOpponents, false),
        (2, ally, ActivationRestriction::OnlyOpponents, false),
        (3, foe, ActivationRestriction::OnlyOpponents, true),
        (4, ally, ActivationRestriction::AnyPlayer, true),
    ];
    let cards = tests
        .iter()
        .map(|(id, controller, permission, _)| {
            let mut host = Program::artifact(None, vec![]);
            host.continuous = Some(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(11),
                selector: PermanentSelector {
                    controller: ControllerSelector::SourceItself,
                    ..Default::default()
                },
                parts: StaticParts(vec![StaticPart::GrantActivatedRestricted {
                    ability: Box::new(granted.clone()),
                    restriction: Some(Box::new(ActivationRestriction::All(vec![
                        permission.clone(),
                        ActivationRestriction::Sorcery,
                    ]))),
                    extra_costs: vec![],
                    hybrid_symbols: vec![],
                    cost_reduction: None,
                }]),
            });
            seed_card(
                *id,
                *controller,
                ObjectDestination::Battlefield {
                    controller: *controller,
                },
                host,
            )
        })
        .collect();
    let mut seed = GameSeed::with_uniform_life(
        seats.to_vec(),
        actor,
        cards,
        tests.iter().map(|t| CardId(t.0)).collect(),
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
    let ctx = test_context(&vocab());
    let game = GameState::initialize_scheduled(
        GameId(79),
        ctx.clone(),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let display = TestDisplay {
        ctx,
        ..TestDisplay::new(&game)
    };
    let binding = NativeBinding::new(
        ctx_id(),
        game.basis().clone(),
        seats
            .into_iter()
            .enumerate()
            .map(|(i, native_seat)| NativeSeatBinding {
                native_seat,
                seat_id: Uuid::from_u128(101 + i as u128),
            })
            .collect(),
        viewer_a(),
    )
    .unwrap();
    let mut scope = NativeScope::new(&game, binding).unwrap();
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    for (id, _, _, expected) in tests {
        let permanent = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(id))
            .unwrap();
        let source = scope.handle_of_object(permanent).unwrap();
        let ab = view
            .snapshot()
            .visible_objects
            .iter()
            .find(|o| o.handle == source)
            .unwrap()
            .abilities
            .iter()
            .find(|a| {
                matches!(
                    scope.reference(&a.handle),
                    Ok(NativeReference::GrantedAbility { .. })
                )
            })
            .expect("grant");
        let result = propose_single(
            &scope,
            &PlayerAction::ActivateUntargetedAbility {
                source,
                ability: ab.handle.clone(),
                payment: None,
            },
        );
        assert_eq!(result.is_ok(), expected, "permission on card {id}");
        assert_eq!(ab.can_activate, Some(expected), "offer for card {id}");
        if let Ok(accepted) = result {
            let window = accepted.candidate().state().execution().window();
            assert_eq!(window.cards().get(permanent).unwrap().tapped(), Some(true));
        }
    }
}

#[test]
fn granted_costs_use_the_effect_even_when_the_printed_id_matches() {
    let mut granted = compile(vec![face(
        "Test Fountain",
        "Artifact",
        "{1}",
        "{B}: You gain 3 life.",
        None,
    )])
    .activated
    .remove(0);
    let id = ActivatedAbilityId(0);
    granted.id = id;
    granted.mana_cost.generic = 2.into();
    let mut host = Program::artifact(None, vec![]);
    host.activated.push(granted.clone());
    // The host's printed ability has an X cost, discards, and is unavailable
    // to its controller. The grant costs {2}{B/G} and a creature, discounted by two.
    host.activation_tables.x_mana_symbols.insert(id, 1);
    host.activation_tables
        .restrictions
        .insert(id, ActivationRestriction::OnlyOpponents);
    host.activation_tables.extra_costs.insert(
        id,
        vec![ExtraActivationCost::DiscardCards {
            count: NonZeroU8::new(1),
            filter: ObjectFilter::any(),
            distinct_names: false,
            whole_hand: false,
            random: false,
        }],
    );
    host.continuous = Some(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(11),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::GrantActivatedRestricted {
            ability: Box::new(granted),
            restriction: Some(Box::new(ActivationRestriction::Sorcery)),
            extra_costs: vec![ExtraActivationCost::SacrificePermanent {
                count: NonZeroU8::new(1),
                filter: ObjectFilter::creature(),
                distinct_names: false,
                count_expr: None,
            }],
            hybrid_symbols: vec![HybridSymbol {
                first: ManaType::Black,
                alternative: HybridAlternative::Mana(ManaType::Green),
            }],
            cost_reduction: Some(Box::new(spellwake_engine::program::ValueExpr::Literal(
                2.into(),
            ))),
        }]),
    });
    let elf = compile(vec![face(
        "Test Elf",
        "Creature — Elf",
        "{1}",
        "",
        Some(("1", "1")),
    )]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, host),
            seed_card(2, SEAT_A, board, elf.clone()),
            seed_card(3, SEAT_A, ObjectDestination::Hand, elf),
        ],
        &[(ManaType::Green, 1)],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let object = |state: &GameState, id| {
        state
            .execution()
            .window()
            .cards()
            .current_identity(CardId(id))
            .unwrap()
    };
    let h = |id| scope.handle_of_object(object(&game, id)).unwrap();
    let ab = view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == h(1))
        .unwrap()
        .abilities
        .iter()
        .find(|a| {
            matches!(
                scope.reference(&a.handle),
                Ok(NativeReference::GrantedAbility { .. })
            )
        })
        .expect("grant");
    let [step] = ab.object_cost_steps.as_slice() else {
        panic!("missing granted sacrifice cost")
    };
    assert!(step.kind == PlayerObjectCostKind::Sacrifice);
    assert!(step.candidates == [h(2)]);
    let offer = ab.activation.as_ref().unwrap();
    assert!(offer.x_choices.is_none());
    assert!(offer.payment.is_some());
    let submit = |id| {
        propose_single(
            &scope,
            &PlayerAction::ActivateWithCostObjects {
                source: h(1),
                ability: ab.handle.clone(),
                objects: vec![h(id)],
                target: None,
                payment: offer.payment.clone(),
            },
        )
    };
    assert!(submit(3).is_err(), "the printed discard is not a sacrifice");
    let accepted = submit(2).unwrap();
    let stack = accepted.candidate().state();
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Green), 0.into());
    let cards = stack.execution().window().cards();
    assert_eq!(
        cards.get(object(stack, 2)).unwrap().zone(),
        ObjectZone::Graveyard(SEAT_A)
    );
    assert_eq!(
        cards.get(object(stack, 3)).unwrap().zone(),
        ObjectZone::Hand(SEAT_A)
    );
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
fn inherited_x_requotes_discounts_and_tax_before_each_payment() {
    use spellwake_engine::{
        characteristics::{InheritAbilityScope, StaticZone},
        program::ValueExpr,
    };
    let mut donor = compile(vec![face(
        "Test Donor",
        "Creature — Elf",
        "{1}",
        "{B}: You gain 3 life.",
        Some(("1", "1")),
    )]);
    // The ability body and label do not hint at X. The donor tables, not
    // the local grant ID or display text, specify the actual payment.
    let ability = &donor.activated[0];
    let id = ability.id;
    let table = &mut donor.activation_tables;
    table.x_mana_symbols.insert(id, 1);
    table
        .mana_cost_reductions
        .insert(id, (ability.mana_cost.clone(), None));
    table
        .cost_reductions
        .insert(id, ValueExpr::Literal(1.into()));
    table
        .cost_increases
        .insert(id, ValueExpr::Literal(1.into()));
    let mut host = Program::artifact(None, vec![]);
    host.continuous = Some(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(11),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::InheritZoneAbilities {
            zone: StaticZone::OwnGraveyard,
            filter: Box::new(ObjectFilter::creature()),
            scope: InheritAbilityScope::Activated,
        }]),
    });
    let (game, display) = fixture(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                host,
            ),
            seed_card(2, SEAT_A, ObjectDestination::Graveyard, donor),
        ],
        &[(ManaType::Green, 2)],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let source = scope.handle_of_object(id).unwrap();
    let granted = view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == source)
        .unwrap()
        .abilities
        .iter()
        .find(|a| {
            matches!(
                scope.reference(&a.handle),
                Ok(NativeReference::GrantedAbility { .. })
            )
        })
        .unwrap();
    assert!(granted.input.as_ref().unwrap().chosen_x);
    let choices = granted
        .activation
        .as_ref()
        .unwrap()
        .x_choices
        .as_ref()
        .unwrap();
    assert_eq!(choices.iter().map(|c| c.x).collect::<Vec<_>>(), [0, 1, 2]);
    let submit = |x: u32, idx: usize| {
        propose_single(
            &scope,
            &PlayerAction::ActivateUntargetedX {
                source: source.clone(),
                ability: granted.handle.clone(),
                chosen_x: RulesCount::try_from(x.to_string()).unwrap(),
                payment: choices[idx].payment.clone(),
            },
        )
    };
    assert!(submit(3, 2).is_err());
    assert!(submit(2, 1).is_err());
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Green), 2.into());
    for (idx, remaining) in [1, 1, 0].into_iter().enumerate() {
        let action = submit(choices[idx].x, idx).unwrap();
        let pending = action.candidate().state();
        assert_eq!(
            pending.execution().mana(SEAT_A, ManaType::Green),
            remaining.into()
        );
        assert_eq!(
            resolve(pending)
                .execution()
                .life_total(SEAT_A)
                .unwrap()
                .clone(),
            23.into()
        );
    }
}

#[test]
fn inherited_modal_choices_keep_each_donors_activation_history() {
    use spellwake_engine::{
        characteristics::{InheritAbilityScope, StaticZone},
        program::{ModalUniqueness, SpellModes},
    };
    let mut donor = compile(vec![face(
        "Test Donor",
        "Creature — Elf",
        "{1}",
        "{1}: You gain 1 life.",
        Some(("1", "1")),
    )]);
    let alternate = compile(vec![face(
        "Test Boost",
        "Artifact",
        "{1}",
        "{1}: You gain 3 life.",
        None,
    )]);
    let ability = &donor.activated[0];
    let mut additional = vec![ability.body.clone(); 3];
    additional.push(alternate.activated[0].body.clone());
    donor.activation_tables.modes.insert(
        ability.id,
        SpellModes {
            minimum: 1,
            maximum: 1,
            conditional_maximum: None,
            allow_repeat: false,
            distinct_targets: false,
            uniqueness: ModalUniqueness::OncePerTurn,
            mode_costs: vec![],
            escalate_mana: None,
            escalate_extra_costs: vec![],
            pawprint_budget: None,
            mode_pawprint_costs: vec![],
            prefix: None,
            suffix: None,
            additional,
            dynamic_count: None,
            random: false,
            up_to_x: false,
            kicked_count: None,
        },
    );
    let mut host = Program::artifact(None, vec![]);
    host.continuous = Some(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(11),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::InheritZoneAbilities {
            zone: StaticZone::OwnGraveyard,
            filter: Box::new(ObjectFilter::creature()),
            scope: InheritAbilityScope::Activated,
        }]),
    });
    let (mut game, display) = fixture(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                host,
            ),
            seed_card(2, SEAT_A, ObjectDestination::Graveyard, donor.clone()),
            seed_card(3, SEAT_A, ObjectDestination::Graveyard, donor),
        ],
        &[(ManaType::Green, 3)],
        SEAT_A,
    );
    for used in 0..=2 {
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let source = scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(1))
                    .unwrap(),
            )
            .unwrap();
        let offers = view
            .snapshot()
            .action_offers
            .iter()
            .filter_map(|offer| {
                let PlayerAction::ActivateModalAbility {
                    source: offered,
                    modes,
                    ..
                } = &offer.action
                else {
                    return None;
                };
                (offered == &source && modes.len() == 1).then_some((modes[0].mode, &offer.action))
            })
            .collect::<Vec<_>>();
        assert_eq!(offers.len(), 10 - used);
        let fifth = offers
            .iter()
            .filter(|(mode, _)| *mode == 4)
            .collect::<Vec<_>>();
        assert_eq!(fifth.len(), 2 - used);
        if let Some((_, action)) = fifth.first() {
            let proposed = propose_single(&scope, action).unwrap();
            let resolved = resolve(proposed.candidate().state());
            assert_eq!(
                resolved.execution().life_total(SEAT_A).unwrap().clone(),
                (23 + 3 * used as i64).into()
            );
            game = resolved;
        }
    }
}
