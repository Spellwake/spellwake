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
            host.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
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
            }));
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
                    Ok(NativeReference::ActivatedAbility {
                        ability: spellwake_engine::characteristics::ActivatedAbilityKey::Granted { .. },
                        ..
                    })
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
    host.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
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
    }));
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
                Ok(NativeReference::ActivatedAbility {
                    ability: spellwake_engine::characteristics::ActivatedAbilityKey::Granted { .. },
                    ..
                })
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
    host.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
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
    }));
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
                Ok(NativeReference::ActivatedAbility {
                    ability: spellwake_engine::characteristics::ActivatedAbilityKey::Granted { .. },
                    ..
                })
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
    host.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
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
    }));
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

#[test]
fn synthetic_novel_granted_ability_flows_end_to_end_through_engine_projection_legal_surface_and_ai_affordances()
 {
    use crate::ai_runtime::affordances::PriorityAffordances;
    use spellwake_engine::{
        activated::{
            ActivatedAbility, ActivatedAbilityId, ActivationRestriction, ExtraActivationCost,
            SourceCost,
        },
        characteristics::{
            ActivatedAbilityKey, EffectiveAbilityId, EffectiveAbilityKind, EffectiveAbilityOrigin,
            ResolvedDuration,
        },
        effects::CounterKind,
        mana::ManaCost,
        program::{BodyTarget, ExecutableBody, Instruction, ObjectFilter},
        toolbox::{CounterOp, MutateObjectSpec, ObjectMutation, ObjectQuery},
    };

    // Synthetic novel granted activated ability combining existing engine primitives:
    //   {1}{G}, Sacrifice a creature: Put two +1/+1 counters on target creature.
    //   Activate only as a sorcery and only once each turn.
    // Notice this exact combination has ZERO card-specific or instruction-matching code
    // in `services/application` or `apps/play`.
    let mut novel_mana_cost = ManaCost::free();
    novel_mana_cost.generic = 1.into();
    novel_mana_cost.required.insert(ManaType::Green, 1.into());
    let novel_ability = ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: novel_mana_cost,
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::filtered_permanent(ObjectFilter::creature()),
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                ObjectMutation::Counters(CounterOp::Add {
                    kind: CounterKind::PlusOne,
                    amount: spellwake_engine::program::ValueExpr::literal(2),
                }),
            )))],
        ),
    };

    let mut relic = Program::artifact(None, vec![]);
    relic.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(99),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::GrantActivatedRestricted {
            ability: Box::new(novel_ability.clone()),
            restriction: Some(Box::new(ActivationRestriction::All(vec![
                ActivationRestriction::Sorcery,
                ActivationRestriction::once_each_turn(),
            ]))),
            extra_costs: vec![ExtraActivationCost::SacrificePermanent {
                count: NonZeroU8::new(1),
                filter: ObjectFilter::creature(),
                distinct_names: false,
                count_expr: None,
            }],
            hybrid_symbols: Vec::new(),
            cost_reduction: None,
        }]),
    }));

    // Also include a synthetic instant spell that grants a temporary UntilEndOfTurn
    // activated ability so we prove engine-owned origin/expiration metadata too.
    let grant_spell = compile(vec![face(
        "Synthetic Boon",
        "Instant",
        "{0}",
        "Target creature gains \"{T}: You gain 4 life.\" until end of turn.",
        None,
    )]);

    let elf = compile(vec![face(
        "Synthetic Elf",
        "Creature — Elf",
        "{G}",
        "",
        Some(("1", "1")),
    )]);
    let bear = compile(vec![face(
        "Synthetic Bear",
        "Creature — Bear",
        "{1}{G}",
        "",
        Some(("2", "2")),
    )]);

    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (mut game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, relic),
            seed_card(2, SEAT_A, board, elf),
            seed_card(3, SEAT_A, board, bear),
            seed_card(4, SEAT_A, ObjectDestination::Hand, grant_spell),
        ],
        &[(ManaType::Green, 2)],
        SEAT_A,
    );

    let object_id = |state: &GameState, card_num: u64| {
        state
            .execution()
            .window()
            .cards()
            .current_identity(CardId(card_num))
            .unwrap()
    };

    // 1. Cast and resolve the synthetic temporary-grant spell targeting the Bear (card 3),
    //    proving a temporary UntilEndOfTurn granted ability exposes full origin/duration metadata.
    {
        let mut scope = scope_for(&game, viewer_a());
        let _ = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let spell_h = scope.handle_of_object(object_id(&game, 4)).unwrap();
        let bear_h = scope.handle_of_object(object_id(&game, 3)).unwrap();
        let cast = propose_single(
            &scope,
            &PlayerAction::CastTargeted {
                source: spell_h,
                target: PlayerTarget::Object { handle: bear_h },
                payment: None,
            },
        )
        .unwrap();
        game = resolve(cast.candidate().state());
    }

    // 2. Verify crates/engine unified EffectiveAbility metadata directly for BOTH objects.
    {
        let evaluated = game.execution().evaluated_characteristics_shared().unwrap();
        let relic_id = object_id(&game, 1);
        let relic_abilities = game.execution().effective_abilities(
            &evaluated,
            evaluated.get(relic_id).unwrap(),
            Some(SEAT_A),
            false,
        );
        let relic_granted = relic_abilities
            .iter()
            .find(|ab| {
                matches!(
                    ab.id,
                    EffectiveAbilityId::Activated(ActivatedAbilityKey::Granted { .. })
                )
            })
            .expect("engine exposes novel granted activated ability on relic");
        assert_eq!(relic_granted.kind, EffectiveAbilityKind::Activated);
        assert!(matches!(
            relic_granted.origin,
            EffectiveAbilityOrigin::ContinuousEffect {
                source_object: Some(src),
                ..
            } if src == relic_id
        ));
        let relic_input = relic_granted.input.as_ref().unwrap();
        assert!(relic_input.selected_cost);
        assert!(relic_input.needs_target);
        assert!(relic_input.sorcery_speed);
        assert!(relic_input.once_per_turn);
        assert_eq!(relic_input.max_per_turn, Some(1));
        assert!(!relic_granted.exhausted);

        let bear_id = object_id(&game, 3);
        let bear_abilities = game.execution().effective_abilities(
            &evaluated,
            evaluated.get(bear_id).unwrap(),
            Some(SEAT_A),
            false,
        );
        let bear_temp = bear_abilities
            .iter()
            .find(|ab| {
                matches!(
                    ab.id,
                    EffectiveAbilityId::Activated(ActivatedAbilityKey::Granted { .. })
                )
            })
            .expect("engine exposes temporary granted activated ability on bear");
        assert_eq!(bear_temp.kind, EffectiveAbilityKind::ActivatedUntargeted);
        assert!(matches!(
            bear_temp.origin,
            EffectiveAbilityOrigin::TemporaryGrant {
                duration: ResolvedDuration::UntilEndOfTurn,
                ..
            }
        ));
        assert!(bear_temp.input.as_ref().unwrap().taps_source);
    }

    // 3. Verify services/application projection -> handles -> legal_surface -> AI affordances
    //    and execute the novel granted ability end-to-end.
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let relic_h = scope.handle_of_object(object_id(&game, 1)).unwrap();
    let elf_h = scope.handle_of_object(object_id(&game, 2)).unwrap();
    let bear_h = scope.handle_of_object(object_id(&game, 3)).unwrap();

    let relic_view = view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == relic_h)
        .unwrap();
    let novel_view = relic_view
        .abilities
        .iter()
        .find(|a| {
            matches!(
                scope.reference(&a.handle),
                Ok(NativeReference::ActivatedAbility {
                    ability: ActivatedAbilityKey::Granted { .. },
                    ..
                })
            )
        })
        .expect("projection exposes novel granted ability under unified ActivatedAbility handle");

    assert_eq!(novel_view.can_activate, Some(true));
    assert!(novel_view.input.as_ref().unwrap().selected_cost);
    assert!(novel_view.input.as_ref().unwrap().needs_target);
    let [step] = novel_view.object_cost_steps.as_slice() else {
        panic!("expected 1 sacrifice cost step for novel granted ability");
    };
    assert!(step.kind == PlayerObjectCostKind::Sacrifice);
    assert!(step.candidates.contains(&elf_h));
    let offer = novel_view.activation.as_ref().expect("activation offer");
    assert!(
        offer
            .targets
            .as_ref()
            .is_some_and(|targets| targets.contains(&PlayerTarget::Object {
                handle: bear_h.clone()
            }))
    );

    // AI affordances layer receives the exact same unified ability without any special-casing.
    let affordances =
        PriorityAffordances::from_legal_surface(view.legal_surface().expect("live legal surface"));
    assert!(
        affordances
            .activatable_abilities
            .contains(&(relic_h.clone(), novel_view.handle.clone())),
        "AI affordances must surface novel granted ability automatically"
    );

    // Execute the novel granted ability: pay {1}{G}, sacrifice Elf (card 2), target Bear (card 3).
    let accepted = propose_single(
        &scope,
        &PlayerAction::ActivateWithCostObjects {
            source: relic_h,
            ability: novel_view.handle.clone(),
            objects: vec![elf_h],
            target: Some(PlayerTarget::Object { handle: bear_h }),
            payment: offer.payment.clone(),
        },
    )
    .expect("novel granted ability translates and executes cleanly");
    let after = resolve(accepted.candidate().state());
    assert_eq!(after.execution().mana(SEAT_A, ManaType::Green), 0.into());
    assert_eq!(
        after
            .execution()
            .window()
            .cards()
            .get(object_id(&after, 2))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(SEAT_A)
    );
    assert_eq!(
        after
            .execution()
            .power_toughness_counters(object_id(&after, 3))
            .unwrap()
            .plus_one,
        2.into(),
        "Bear received +2/+2 in +1/+1 counters from novel granted ability"
    );
}

#[test]
fn a2_2_synthetic_new_card_end_to_end_zero_service_code() {
    use crate::{
        ai_runtime::affordances::PriorityAffordances,
        player_wire::{AttackerAssignment, PlayerChoice},
    };
    use spellwake_engine::{
        activated::{ActivatedAbility, ActivatedAbilityId, ExtraActivationCost, SourceCost},
        characteristics::{
            BlockingRestriction, CombatDeclarationTax, CombatTaxDefenderScope, ControllerSelector,
            KeywordAbility, PermanentSelector, StaticAbilityId, StaticContinuousAbility,
            StaticPart, StaticParts,
        },
        effects::CounterKind,
        mana::ManaCost,
        program::{BodyTarget, CardType, ExecutableBody, Instruction, ObjectFilter, ValueExpr},
        toolbox::{CounterOp, MutateObjectSpec, ObjectMutation, ObjectQuery},
    };
    use std::num::NonZeroU8;

    let object_id = |state: &GameState, card_num: u64| {
        state
            .execution()
            .window()
            .cards()
            .current_identity(CardId(card_num))
            .unwrap()
    };

    // Synthetic Card A ("A2.2 Synthetic Engine Relic"): grants controlled creatures a
    // brand-new combination of existing engine mechanics:
    //   "{1}{G}, Sacrifice a creature: Put two +1/+1 counters on target creature."
    // with ZERO lines of card-specific or rules-probing code in `services/application`.
    let granted_ab = ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost {
            generic: 1.into(),
            required: BTreeMap::from([(ManaType::Green, 1.into())]),
        },
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::filtered_permanent(ObjectFilter::creature()),
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                ObjectMutation::Counters(CounterOp::Add {
                    kind: CounterKind::PlusOne,
                    amount: ValueExpr::Literal(2.into()),
                }),
            )))],
        ),
    };
    let mut synthetic_relic = named(Program::enchantment(None), "A2.2 Synthetic Engine Relic");
    synthetic_relic.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(9902),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceController,
            required_types: BTreeSet::from([CardType::Creature]),
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::GrantActivatedRestricted {
            ability: Box::new(granted_ab),
            restriction: None,
            extra_costs: vec![ExtraActivationCost::SacrificePermanent {
                count: NonZeroU8::new(1),
                filter: ObjectFilter::creature(),
                distinct_names: false,
                count_expr: None,
            }],
            hybrid_symbols: Vec::new(),
            cost_reduction: None,
        }]),
    }));

    // Synthetic Card B ("A2.2 Synthetic Combat Ward"): imposes a {2} attack tax on all
    // creatures attacking its controller, proved end-to-end through `DecisionSession` ->
    // `/combat-probe` structured response with ZERO service rules logic.
    let mut synthetic_ward = named(Program::enchantment(None), "A2.2 Synthetic Combat Ward");
    synthetic_ward.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(9903),
        selector: PermanentSelector {
            required_types: BTreeSet::from([CardType::Creature]),
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
            CombatDeclarationTax {
                applies_to_attack: true,
                applies_to_block: false,
                opposing_filter: None,
                taxes_blockers_of_self: false,
                defender_scope: CombatTaxDefenderScope::TaxControllerOnly,
                generic_mana: Some(ValueExpr::Literal(2.into())),
                life: None,
                extra_cost: None,
                tax_controller: None,
                tax_source: None,
            },
        ))]),
    }));

    // Synthetic Card C ("A2.2 Synthetic Forced March"): forces all creatures to attack each
    // combat if able (CR 508.1d, without tax), proved through `/combat-probe`.
    let mut synthetic_march = named(Program::enchantment(None), "A2.2 Synthetic Forced March");
    synthetic_march.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(9904),
        selector: PermanentSelector {
            required_types: BTreeSet::from([CardType::Creature]),
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::MustAttackEachCombatIfAble,
        )]),
    }));

    let bear = |label: &str| {
        let mut prog = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
        prog.printed_keywords.insert(KeywordAbility::Haste);
        named(prog, label)
    };
    let board_a = ObjectDestination::Battlefield { controller: SEAT_A };
    let board_b = ObjectDestination::Battlefield { controller: SEAT_B };

    // Phase 1: Priority projection + AI affordances on Synthetic Card A.
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, board_a, synthetic_relic),
        seed_card(2, SEAT_A, board_a, bear("A2.2 Bear Alpha")),
        seed_card(3, SEAT_A, board_a, bear("A2.2 Bear Beta")),
        seed_card(
            4,
            SEAT_A,
            board_a,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            5,
            SEAT_A,
            board_a,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .expect("project synthetic card A");
    let snap = view.snapshot();
    let alpha_h = scope.handle_of_object(object_id(&state, 2)).unwrap();
    let beta_h = scope.handle_of_object(object_id(&state, 3)).unwrap();
    let alpha_obj = snap
        .visible_objects
        .iter()
        .find(|o| o.handle == alpha_h)
        .unwrap();
    let granted_view = alpha_obj
        .abilities
        .iter()
        .find(|a| a.can_activate == Some(true) && !a.object_cost_steps.is_empty())
        .expect("DecisionSession + projection must surface granted sacrifice+target ability");
    assert!(
        granted_view.object_cost_steps[0]
            .candidates
            .contains(&beta_h)
    );

    // Phase 1b: PR A2.3 `/decision-probe` (`object-cost` & `mana-plan`) on Synthetic Card A
    // drives interactive step legality and staged land-tap planning directly from `DecisionSession`
    // with ZERO client solver math and ZERO service rules code.
    let obj_cost_empty = crate::api::decision_probe_test(
        &scope,
        snap,
        view.legal_surface(),
        serde_json::json!({
            "viewerSeatId": viewer_a(),
            "basis": snap.basis,
            "requestId": Uuid::new_v4(),
            "kind": "object-cost",
            "source": alpha_h,
            "ability": granted_view.handle,
            "selected": [],
        }),
    )
    .expect("object-cost probe empty");
    assert_eq!(obj_cost_empty["complete"], serde_json::json!(false));
    assert_eq!(obj_cost_empty["canSubmit"], serde_json::json!(false));
    assert!(
        obj_cost_empty["legalNextCandidates"]
            .as_array()
            .is_some_and(|xs| xs.contains(&serde_json::json!(beta_h))),
        "object-cost probe must surface beta as legal sacrifice candidate: {obj_cost_empty}"
    );
    let obj_cost_done = crate::api::decision_probe_test(
        &scope,
        snap,
        view.legal_surface(),
        serde_json::json!({
            "viewerSeatId": viewer_a(),
            "basis": snap.basis,
            "requestId": Uuid::new_v4(),
            "kind": "object-cost",
            "source": alpha_h,
            "ability": granted_view.handle,
            "selected": [beta_h],
        }),
    )
    .expect("object-cost probe completed");
    assert_eq!(obj_cost_done["complete"], serde_json::json!(true));
    assert_eq!(obj_cost_done["canSubmit"], serde_json::json!(true));

    // Staged reversible land tap -> engine `mana-plan` batches the staged tap + granted activation.
    let forest_h = scope.handle_of_object(object_id(&state, 4)).unwrap();
    let forest_mana_ab = snap
        .visible_objects
        .iter()
        .find(|o| o.handle == forest_h)
        .unwrap()
        .abilities
        .iter()
        .find(|a| a.kind == PlayerAbilityKind::Mana)
        .unwrap()
        .handle
        .clone();
    let illegal_mana_plan = crate::api::decision_probe_test(
        &scope,
        snap,
        view.legal_surface(),
        serde_json::json!({
            "viewerSeatId": viewer_a(),
            "basis": snap.basis,
            "requestId": Uuid::new_v4(),
            "kind": "mana-plan",
            "stagedTaps": [{ "source": forest_h, "ability": forest_mana_ab }],
            "action": {
                "kind": "activate-with-cost-objects",
                "source": alpha_h,
                "ability": granted_view.handle,
                "objects": [beta_h],
                "target": { "kind": "seat", "seatId": viewer_b() },
                "payment": null
            },
            "autoTap": true
        }),
    )
    .expect("illegal mana-plan probe");
    assert_eq!(illegal_mana_plan["valid"], serde_json::json!(false));

    let mana_plan = crate::api::decision_probe_test(
        &scope,
        snap,
        view.legal_surface(),
        serde_json::json!({
            "viewerSeatId": viewer_a(),
            "basis": snap.basis,
            "requestId": Uuid::new_v4(),
            "kind": "mana-plan",
            "stagedTaps": [{ "source": forest_h, "ability": forest_mana_ab }],
            "action": {
                "kind": "activate-with-cost-objects",
                "source": alpha_h,
                "ability": granted_view.handle,
                "objects": [beta_h],
                "target": { "kind": "object", "handle": alpha_h },
                "payment": null
            },
            "autoTap": true
        }),
    )
    .expect("mana-plan probe");
    assert_eq!(
        mana_plan["valid"],
        serde_json::json!(true),
        "DecisionSession mana-plan must validate staged tap + granted activation: {mana_plan}"
    );
    assert!(
        mana_plan["actions"]
            .as_array()
            .is_some_and(|xs| xs.len() >= 3),
        "mana-plan must return staged tap + auto-tap + granted activation: {mana_plan}"
    );

    // AI affordances receive the exact same engine-owned discovery & verifier.
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    assert!(
        aff.activatable_abilities
            .contains(&(alpha_h.clone(), granted_view.handle.clone())),
        "AI affordances must expose the synthetic granted ability with zero service rules code"
    );

    let advance_to_combat_decision = |mut st: GameState| -> GameState {
        while st.pending_decision().is_none() {
            let holder = match st.execution().window().phase() {
                spellwake_engine::stack_window::WindowPhase::Priority(
                    spellwake_engine::priority::PriorityPhase::Ready { holder },
                ) => holder,
                other => panic!("unexpected phase advancing to DeclareAttackers: {other:?}"),
            };
            st = st
                .advance(GameInput {
                    basis: st.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("pass to DeclareAttackers")
                .into_state();
        }
        st
    };

    // Phase 2a: Structured `/combat-probe` on Synthetic Card C (mandatory attack without tax).
    let march_state = advance_to_combat_decision(scheduled_state(
        vec![
            seed_card(1, SEAT_A, board_a, bear("A2.2 Mandatory Attacker")),
            seed_card(2, SEAT_B, board_b, synthetic_march),
        ],
        vec![],
        Step::BeginningCombat,
    ));
    let mut mscope = scope_for(&march_state, viewer_a());
    let mview = mscope
        .project_with_facts(
            &live_metadata(&march_state),
            &TestDisplay::new(&march_state),
        )
        .expect("project synthetic mandatory combat state");
    let msnap = mview.snapshot();
    let mdec = msnap.decisions[0].decision.clone();
    let empty_probe = crate::api::probe_test(
        &mscope,
        msnap,
        serde_json::json!({
            "viewerSeatId": viewer_a(),
            "command": {
                "basis": msnap.basis,
                "requestId": Uuid::new_v4(),
                "action": {
                    "kind": "choose",
                    "decision": mdec,
                    "response": { "kind": "attackers", "assignments": [] }
                }
            }
        }),
    )
    .expect("structured mandatory combat probe response");
    assert_eq!(empty_probe["canSubmit"], serde_json::json!(false));
    assert_eq!(empty_probe["requiresDeclaration"], serde_json::json!(true));
    assert!(
        empty_probe["reasons"].as_array().is_some_and(|rs| rs
            .iter()
            .any(|r| r["kind"] == "attack-requirement-unsatisfied")),
        "structured combat probe must report attack-requirement-unsatisfied: {empty_probe}"
    );

    // Phase 2b: Structured `/combat-probe` on Synthetic Card B ({2} attack tax).
    let combat_state = advance_to_combat_decision(scheduled_state(
        vec![
            seed_card(1, SEAT_A, board_a, bear("A2.2 Taxed Attacker")),
            seed_card(2, SEAT_B, board_b, synthetic_ward),
            seed_card(
                3,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed_card(
                4,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
        ],
        vec![],
        Step::BeginningCombat,
    ));
    let mut cscope = scope_for(&combat_state, viewer_a());
    let cview = cscope
        .project_with_facts(
            &live_metadata(&combat_state),
            &TestDisplay::new(&combat_state),
        )
        .expect("project synthetic combat state");
    let csnap = cview.snapshot();
    let dec = csnap.decisions[0].decision.clone();
    let atk_h = cscope
        .handle_of_object(object_id(&combat_state, 1))
        .unwrap();

    // Valid attackers draft -> canSubmit=true + structured taxes.generic == "2".
    let full_probe = crate::api::probe_test(
        &cscope,
        csnap,
        serde_json::json!({
            "viewerSeatId": viewer_a(),
            "command": {
                "basis": csnap.basis,
                "requestId": Uuid::new_v4(),
                "action": {
                    "kind": "choose",
                    "decision": dec,
                    "response": PlayerChoice::Attackers {
                        assignments: vec![AttackerAssignment {
                            attacker: atk_h,
                            defender: PlayerTarget::Seat { seat_id: viewer_b() },
                            band: None,
                        }]
                    }
                }
            }
        }),
    )
    .expect("structured valid combat probe response");
    assert_eq!(full_probe["canSubmit"], serde_json::json!(true));
    assert_eq!(full_probe["taxes"]["generic"], serde_json::json!("2"));
    assert_eq!(full_probe["taxes"]["payable"], serde_json::json!(true));
}
