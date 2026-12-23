use super::*;

fn target_life_charge(
    per_target: u16,
    self_only: bool,
) -> spellwake_engine::characteristics::StaticContinuousAbility {
    use spellwake_engine::{
        activated::{ExtraActivationCost, ExtraLifeCost},
        characteristics::{
            AdditionalCostScale, SpellCostModifier, StaticAbilityId, StaticContinuousAbility,
        },
        program::ObjectFilter,
    };
    StaticContinuousAbility::CostModifier {
        id: StaticAbilityId(11),
        modifier: SpellCostModifier::AdditionalExtraCost {
            filter: Box::new(ObjectFilter::any()),
            cost: Box::new(ExtraActivationCost::PayLife(ExtraLifeCost::Fixed(
                per_target,
            ))),
            is_activation: false,
            mana_abilities_only: false,
            self_only,
            scale: AdditionalCostScale::PerTarget,
        },
    }
}

#[test]
fn discount_for_an_own_recipient_still_works_without_full_mana() {
    let spell = compile(vec![face(
        "This Town Ain't Big Enough",
        "Instant",
        "{4}{U}",
        "This spell costs {3} less to cast if it targets a permanent you control.\nReturn up to two target nonland permanents to their owners' hands.",
        None,
    )]);
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    for (id, owner) in [(2, SEAT_A), (3, SEAT_B)] {
        cards.push(seed_card(
            id,
            owner,
            ObjectDestination::Battlefield { controller: owner },
            named(
                Program::creature(None, 2.into(), 3.into(), BTreeSet::new()),
                "Bear",
            ),
        ));
    }
    let (game, display) = fixture(cards, &[(ManaType::Blue, 2)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    let obj = |id| PlayerTarget::Object {
        handle: scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap(),
            )
            .unwrap(),
    };
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].minimum, Some(1));
    assert!(slots[0].require_each_of == [vec![obj(2)]]);
    for ids in [vec![], vec![3], vec![2], vec![2, 2], vec![2, 3], vec![3, 2]] {
        let targets = ids.iter().copied().map(obj).collect::<Vec<_>>();
        let action = serde_json::from_value(serde_json::json!({
            "kind":"cast-with-resources","source":offer.source,"resources":[],
            "permanentTargets":targets,"payment":offer.payment,"target":null
        }))
        .unwrap();
        let result = propose_single(&scope, &action);
        assert_eq!(result.is_ok(), ids.contains(&2) && ids != [2, 2], "{ids:?}");
        if let Ok(cast) = result {
            let staged = cast.candidate().state();
            assert_eq!(staged.execution().mana(SEAT_A, ManaType::Blue), 0.into());
            let done = resolve(staged);
            let board = done.execution().window().cards();
            for (card, owner) in [(2, SEAT_A), (3, SEAT_B)] {
                assert_eq!(
                    board
                        .get(board.current_identity(CardId(card)).unwrap())
                        .unwrap()
                        .zone(),
                    if ids.contains(&card) {
                        ObjectZone::Hand(owner)
                    } else {
                        ObjectZone::Battlefield
                    }
                );
            }
        }
    }
}

#[test]
fn target_discount_extends_x_only_for_the_qualifying_recipient() {
    let spell = compile(vec![face(
        "Torch Breath",
        "Instant",
        "{X}{R}",
        "This spell costs {2} less to cast if it targets a blue permanent.\nThis spell can't be countered.\nTorch Breath deals X damage to target creature or planeswalker.",
        None,
    )]);
    assert!(matches!(
        spell.cast_reductions.as_slice(),
        [spellwake_engine::program::CastReduction::IfTargets { discount: 2, .. }]
    ));
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    for id in 2..=3 {
        let mana = (id == 2).then(|| ManaCost::one(ManaType::Blue));
        cards.push(seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            named(
                Program::creature(mana, 2.into(), 3.into(), BTreeSet::new()),
                "Bear",
            ),
        ));
    }
    let (game, display) = fixture(cards, &[(ManaType::Red, 3)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    let obj = |id| PlayerTarget::Object {
        handle: scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap(),
            )
            .unwrap(),
    };
    let prices = offer.x_choices.as_ref().unwrap();
    assert_eq!(
        prices.iter().map(|p| p.x).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    let discounts = offer.cost_options.as_ref().unwrap();
    assert_eq!(
        discounts.iter().map(|p| p.x).collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    let (prompt, _) =
        crate::ai_runtime::compact::compact_prompt_with_affordances(snapshot, &aff, &[], None)
            .unwrap();
    assert!(prompt.contains("\"target_prices\":"));
    for x in 0..=5_i64 {
        for id in [2, 3] {
            let due = 1 + (x - if id == 2 { 2 } else { 0 }).max(0);
            let action = |payment: Option<PlayerPayment>| -> PlayerAction {
                serde_json::from_value(serde_json::json!({"kind":"cast-with-resources",
                    "source":offer.source,"target":obj(id),"resources":[],"chosenX":x.to_string(),"payment":payment})).unwrap()
            };
            for (index, cost) in ["{R}", "{1}{R}", "{2}{R}"].iter().enumerate() {
                let payment = mana_plans(&ParsedManaCost::parse(cost), snapshot, &[])[0]
                    .payment
                    .clone();
                let attempt = propose_single(&scope, &action(Some(payment)));
                assert_eq!(
                    attempt.is_ok(),
                    index as i64 + 1 == due,
                    "X={x}, recipient={id}, paid={cost}"
                );
            }
            let command = PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: snapshot.basis.clone(),
                action: action(None),
            };
            let AiActionPlan::Single(result) =
                crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                    AiActionPlan::Single(Box::new(command)),
                    snapshot,
                    &aff,
                    &snapshot.basis,
                )
                .0
            else {
                panic!("floating mana")
            };
            let attempt = propose_single(&scope, &result.action);
            assert_eq!(attempt.is_ok(), due <= 3, "AI X={x}, recipient={id}");
            if let Ok(cast) = attempt {
                let staged = cast.candidate().state();
                assert_eq!(
                    staged.execution().mana(SEAT_A, ManaType::Red),
                    (3 - due).into()
                );
                let done = resolve(staged);
                let board = done.execution().window().cards();
                for card in [2, 3] {
                    assert_eq!(
                        board
                            .get(board.current_identity(CardId(card)).unwrap())
                            .unwrap()
                            .zone(),
                        if card == id && x >= 3 {
                            ObjectZone::Graveyard(SEAT_B)
                        } else {
                            ObjectZone::Battlefield
                        }
                    );
                }
            }
        }
    }
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 3.into());
    if let Some(path) = std::env::var_os("SPELLWAKE_TARGET_X_PRICE_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"offer":offer,"blue":obj(2),"other":obj(3)}))
                .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn conditional_target_prices_preserve_both_partitions_and_reject_cross_payment() {
    use spellwake_engine::program::{CastReduction, ObjectFilter, ValueExpr};
    let mut exports = Vec::new();
    for (name, text, width) in [
        ("Single", "Destroy target creature.", 1),
        ("Optional", "Destroy up to two target creatures.", 2),
        (
            "Arc Trail",
            "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
            3,
        ),
    ] {
        for surcharge in [false, true] {
            let mut spell = compile(vec![face(name, "Sorcery", "{1}{R}", text, None)]);
            let filter = Box::new(ObjectFilter::creature().controlled());
            spell.cast_reductions.push(if surcharge {
                CastReduction::Increase {
                    amount: Box::new(ValueExpr::Literal(3.into())),
                    condition: None,
                    if_targets: Some(filter),
                }
            } else {
                CastReduction::IfTargets {
                    filter,
                    discount: 1,
                }
            });
            let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
            for id in 2..=5 {
                let owner = if id == 5 { SEAT_A } else { SEAT_B };
                cards.push(seed_card(
                    id,
                    owner,
                    ObjectDestination::Battlefield { controller: owner },
                    named(
                        Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
                        "Bear",
                    ),
                ));
            }
            let (game, display) = fixture(cards, &[(ManaType::Red, 5)], SEAT_A);
            let mut scope = scope_for(&game, viewer_a());
            let view = scope
                .project_with_facts(&live_metadata(&game), &display)
                .unwrap();
            let snapshot = view.snapshot();
            let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
            let handle = |id| {
                scope
                    .handle_of_object(
                        game.execution()
                            .window()
                            .cards()
                            .current_identity(CardId(id))
                            .unwrap(),
                    )
                    .unwrap()
            };
            let obj = |id| PlayerTarget::Object { handle: handle(id) };
            let choices = offer
                .cost_options
                .as_ref()
                .expect("ordinary and conditional prices");
            assert_eq!(choices.len(), 2);
            let amounts = [2, if surcharge { 5 } else { 1 }];
            let mut domains = (2..=5).map(obj).collect::<Vec<_>>();
            if width == 3 {
                domains.extend([
                    PlayerTarget::Seat {
                        seat_id: viewer_a(),
                    },
                    PlayerTarget::Seat {
                        seat_id: viewer_b(),
                    },
                ]);
            }
            let mut rows = Vec::new();
            if width == 2 {
                rows.push(vec![]);
            }
            for a in &domains {
                if width != 3 {
                    rows.push(vec![a.clone()]);
                }
                if width != 1 {
                    rows.extend(
                        domains
                            .iter()
                            .filter(|b| *b != a)
                            .map(|b| vec![a.clone(), b.clone()]),
                    );
                }
            }
            for (index, price) in choices.iter().enumerate() {
                let paid = amounts[index];
                let payment = &price.payment.as_ref().unwrap().spend;
                assert_eq!(payment.len(), 1);
                assert_eq!(String::from(payment[0].amount.clone()), paid.to_string());
                for picks in &rows {
                    let expected = picks.contains(&obj(5)) == (index == 1);
                    let action = if width == 1 {
                        assert_eq!(
                            price.targets.as_ref().unwrap().contains(&picks[0]),
                            expected
                        );
                        let ui_request = serde_json::from_value(serde_json::json!({
                            "kind":"cast-with-resources","source":handle(1),"resources":[],
                            "target":picks[0],"payment":price.payment
                        }))
                        .unwrap();
                        assert_eq!(propose_single(&scope, &ui_request).is_ok(), expected);
                        PlayerAction::CastTargeted {
                            source: handle(1),
                            target: picks[0].clone(),
                            payment: price.payment.clone(),
                        }
                    } else {
                        let mut request = serde_json::json!({"kind":"cast-with-resources","source":handle(1),
                            "target":null,"payment":price.payment,"resources":[]});
                        let slots = price.slots.as_ref().unwrap();
                        if width == 2 {
                            assert_eq!(slots[0].minimum, Some(index as u16));
                            assert_eq!(slots[0].targets.len(), 3 + index);
                            assert_eq!(slots[0].require_each_of.len(), index);
                            request["permanentTargets"] = serde_json::json!(picks);
                        } else {
                            assert_eq!(slots[0].tuples.contains(picks), expected);
                            request["slotTargets"] = serde_json::json!([[picks[0]], [picks[1]]]);
                        }
                        serde_json::from_value(request).unwrap()
                    };
                    let result = propose_single(&scope, &action);
                    assert_eq!(
                        result.is_ok(),
                        expected,
                        "{name} surcharge={surcharge} price={paid}"
                    );
                    if let Ok(cast) = result {
                        let staged = cast.candidate().state();
                        assert_eq!(
                            staged.execution().mana(SEAT_A, ManaType::Red),
                            (5_i64 - paid).into()
                        );
                        if width == 3 && picks.as_slice() == [obj(5), obj(4)] {
                            let done = resolve(staged);
                            let board = done.execution().window().cards();
                            for id in 2..=5 {
                                assert_eq!(
                                    board
                                        .get(board.current_identity(CardId(id)).unwrap())
                                        .unwrap()
                                        .zone(),
                                    if id == 5 {
                                        ObjectZone::Graveyard(SEAT_A)
                                    } else {
                                        ObjectZone::Battlefield
                                    }
                                );
                            }
                        }
                    }
                }
            }
            let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
            let (prompt, _) = crate::ai_runtime::compact::compact_prompt_with_affordances(
                snapshot,
                &aff,
                &[],
                None,
            )
            .unwrap();
            assert!(prompt.contains(if width == 3 {
                "\"ordered_targets\":"
            } else {
                "\"target_prices\":"
            }));
            {
                for (index, id) in [4, 5].into_iter().enumerate() {
                    let action = if width == 1 {
                        PlayerAction::CastTargeted {
                            source: handle(1),
                            target: obj(id),
                            payment: None,
                        }
                    } else if width == 2 {
                        serde_json::from_value(serde_json::json!({"kind":"cast-with-resources","source":handle(1),"target":null,
                            "payment":null,"resources":[],"permanentTargets":[obj(2),obj(id)]})).unwrap()
                    } else {
                        serde_json::from_value(serde_json::json!({"kind":"cast-with-resources","source":handle(1),"target":null,
                            "payment":null,"resources":[],"slotTargets":[[obj(2)],[obj(id)]]})).unwrap()
                    };
                    let command = PlayerCommand {
                        request_id: Uuid::new_v4(),
                        basis: snapshot.basis.clone(),
                        action,
                    };
                    let AiActionPlan::Single(result) =
                        crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                            AiActionPlan::Single(Box::new(command)),
                            snapshot,
                            &aff,
                            &snapshot.basis,
                        )
                        .0
                    else {
                        panic!("mana already floating")
                    };
                    let cast = propose_single(&scope, &result.action).unwrap();
                    assert_eq!(
                        cast.candidate()
                            .state()
                            .execution()
                            .mana(SEAT_A, ManaType::Red),
                        (5 - amounts[index]).into()
                    );
                }
            }
            assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 5.into());
            assert!(game.execution().window().entries().is_empty());
            exports.push(
                serde_json::json!({"offer":offer,"width":width,"surcharge":surcharge,
                "required":obj(5),"picks":rows}),
            );
        }
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_TARGET_PRICE_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(&exports).unwrap()).unwrap();
    }
}

#[test]
fn per_target_life_charges_scalar_flat_and_ordered_announcements_before_resolution() {
    let bear = named(
        Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        "Bear",
    );
    for (name, text, width) in [
        ("Single", "Destroy target creature.", 1u16),
        ("Pair", "Destroy two target creatures.", 2),
        (
            "Arc Trail",
            "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
            2,
        ),
    ] {
        let printed = compile(vec![face(name, "Sorcery", "{R}", text, None)]);
        for self_only in [false, true] {
            for tax in [3, 20 / width, 20 / width + 1] {
                let mut spell = printed.clone();
                let mut permanent = Program::artifact(None, vec![]);
                let rule = target_life_charge(tax, self_only);
                if self_only {
                    spell.continuous = Some(rule)
                } else {
                    permanent.continuous = Some(rule)
                }
                let zone = ObjectDestination::Battlefield { controller: SEAT_B };
                let (game, display) = fixture(
                    vec![
                        seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
                        seed_card(2, SEAT_B, zone, bear.clone()),
                        seed_card(3, SEAT_B, zone, bear.clone()),
                        seed_card(4, SEAT_B, zone, named(permanent, "Price")),
                    ],
                    &[(ManaType::Red, 1)],
                    SEAT_A,
                );
                let mut scope = scope_for(&game, viewer_a());
                let view = scope
                    .project_with_facts(&live_metadata(&game), &display)
                    .unwrap();
                let snapshot = view.snapshot();
                let handle = |id| {
                    scope
                        .handle_of_object(
                            game.execution()
                                .window()
                                .cards()
                                .current_identity(CardId(id))
                                .unwrap(),
                        )
                        .unwrap()
                };
                let target = |id| PlayerTarget::Object { handle: handle(id) };
                let payment = mana_plans(&ParsedManaCost::parse("{R}"), snapshot, &[])[0]
                    .payment
                    .clone();
                let action = if width == 1 {
                    PlayerAction::CastTargeted {
                        source: handle(1),
                        target: target(2),
                        payment: Some(payment),
                    }
                } else {
                    let mut request = serde_json::json!({"kind":"cast-with-resources","source":handle(1),"target":null,"payment":payment,"resources":[]});
                    if name == "Pair" {
                        request["permanentTargets"] = serde_json::json!([target(2), target(3)]);
                    } else {
                        request["slotTargets"] = serde_json::json!([[target(2)], [target(3)]]);
                    }
                    serde_json::from_value(request).unwrap()
                };
                let expected = 20 - i64::from(tax * width);
                let offered = snapshot
                    .cast_offers
                    .iter()
                    .flatten()
                    .any(|p| p.source == handle(1));
                assert_eq!(offered, expected >= 0, "{name} tax {tax} self {self_only}");
                let attempt = propose_single(&scope, &action);
                assert_eq!(
                    attempt.is_ok(),
                    expected >= 0,
                    "{name} tax {tax} self {self_only}"
                );
                if let Ok(cast) = attempt {
                    let paid = cast.candidate().state().execution();
                    assert_eq!(paid.life_total(SEAT_A), Some(&expected.into()));
                    assert_eq!(paid.mana(SEAT_A, ManaType::Red), 0.into());
                }
                assert_eq!(game.execution().life_total(SEAT_A), Some(&20.into()));
                assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 1.into());
                assert!(game.execution().window().entries().is_empty());
            }
        }
    }
}

#[test]
fn variable_life_price_preserves_every_target_up_to_the_affordable_limit() {
    let mut spell = compile(vec![face(
        "Variable",
        "Sorcery",
        "{R}",
        "Destroy up to three target creatures.",
        None,
    )]);
    let spellwake_engine::program::ProgramKind::Spell(def) = &mut spell.kind else {
        panic!("spell")
    };
    // Exercise the compact domain above eight picks before applying the
    // life charge. The affordable domain crosses back below that boundary.
    def.body.permanent_target_bounds = Some((0, 12));
    spell.continuous = Some(target_life_charge(3, true));
    let bear = named(
        Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        "Bear",
    );
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=13).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            bear.clone(),
        )
    }));
    let (game, display) = fixture(cards, &[(ManaType::Red, 1)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 6);
    assert_eq!(slots[0].minimum, Some(0));
    assert!(slots.iter().all(|s| s.targets.len() == 12));
    for count in 0..=12 {
        let mut action = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources {
            permanent_targets, ..
        } = &mut action
        else {
            panic!("cast")
        };
        *permanent_targets = slots[0].targets.iter().rev().take(count).cloned().collect();
        let attempt = propose_single(&scope, &action);
        assert_eq!(attempt.is_ok(), count <= 6);
        if let Ok(cast) = attempt {
            let paid = cast.candidate().state().execution();
            assert_eq!(
                paid.life_total(SEAT_A),
                Some(&(20 - 3 * count as i64).into())
            );
        }
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_TARGET_LIFE_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(offer).unwrap()).unwrap();
    }
}

#[test]
fn every_pair_price_still_requires_a_reachable_flagbearer() {
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    spell
        .additional_cast_costs
        .push(spellwake_engine::program::AdditionalCastCost::Kicker(
            ManaCost::one(ManaType::Red),
        ));
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
            required_creature(2, SEAT_B, "Flagbearer"),
        ],
        &[(ManaType::Red, 3)],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let prices = offer.cost_options.as_ref().unwrap();
    assert_eq!(prices.len(), 2);
    for (n, price) in prices.iter().enumerate() {
        assert_eq!(price.additional.len(), n);
        let slots = price.slots.as_ref().unwrap();
        assert_eq!(slots[0].tuples.len(), 4);
        for a in &slots[0].targets {
            for b in &slots[1].targets {
                let required = |t: &PlayerTarget| matches!(t, PlayerTarget::Object { .. });
                let valid = a != b && (required(a) || required(b));
                assert_eq!(slots[0].tuples.contains(&vec![a.clone(), b.clone()]), valid);
                let mut action = cast(&offer.source, price);
                let PlayerAction::CastWithResources { slot_targets, .. } = &mut action else {
                    panic!("two slots")
                };
                *slot_targets = vec![vec![a.clone()], vec![b.clone()]];
                let attempt = propose_single(&scope, &action);
                assert_eq!(attempt.is_ok(), valid);
                if let Ok(paid) = attempt {
                    let mana = paid
                        .candidate()
                        .state()
                        .execution()
                        .mana(SEAT_A, ManaType::Red);
                    assert_eq!(mana, (1 - n as i64).into());
                }
            }
        }
    }
}

#[test]
fn ordered_x_prices_and_ai_preserve_the_same_grouped_cast() {
    check_ordered_x(false);
}

#[test]
fn a_paid_x_zero_option_keeps_both_ordinary_x_choices_in_the_ai_surface() {
    check_ordered_x(true);
}

fn check_ordered_x(kicker: bool) {
    use crate::ai_runtime::{
        affordances::auto_tap_plan_with_affordances, compact::compact_prompt_with_affordances,
    };
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    // Isolate target routing for a spell with an extra X in the price.
    spell.x_mana_symbols = 1;
    if kicker {
        spell
            .additional_cast_costs
            .push(spellwake_engine::program::AdditionalCastCost::Kicker(
                ManaCost::one(ManaType::Red),
            ));
    }
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=3).map(|id| {
        seed_card(
            id,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
                "Mountain",
            ),
        )
    }));
    let (game, display) = fixture(cards, &[(ManaType::Red, 1)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    assert!(offer.slots.is_none());
    if kicker {
        let prices = offer.cost_options.as_ref().unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].x, Some(0));
        assert_eq!(prices[0].additional.len(), 1);
        assert_eq!(prices[0].taps.len(), 2);
    }
    let choices = offer.x_choices.as_ref().unwrap();
    assert_eq!(choices.len(), 2);
    for (x, choice) in choices.iter().enumerate() {
        assert_eq!(choice.x as usize, x);
        assert_eq!(choice.taps.len(), x + 1);
        assert!(choice.use_slot_targets);
        assert_eq!(choice.slots.as_ref().unwrap()[0].tuples.len(), 2);
    }
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    let (prompt, codec) = compact_prompt_with_affordances(snapshot, &aff, &[], None).unwrap();
    assert!(prompt.contains("\"ordered_targets\":"));
    assert!(prompt.contains("\"action\":\"cast-with-resources\""));
    assert!(!prompt.contains("n1."));
    for kind in ["cast-targeted", "cast-untargeted"] {
        let mut action = serde_json::json!({
            "kind":kind, "source":codec.short_of(offer.source.as_str()).unwrap(), "payment": null
        });
        if kind == "cast-targeted" {
            action["target"] = serde_json::json!("opp");
        }
        let parsed = codec
            .expand_reply(
                &serde_json::json!({"action":action}).to_string(),
                &snapshot.basis,
            )
            .unwrap();
        let (plan, color) =
            auto_tap_plan_with_affordances(parsed.plan, snapshot, &aff, &snapshot.basis);
        assert!(matches!(plan, AiActionPlan::Single(_)) && color.is_none());
        assert!(
            crate::ai_runtime::affordances::diagnose_rejection(&plan, &aff, &codec, "invalid")
                .contains("slotTargets")
        );
    }
    let choose = |first, second, x, pay_kicker: bool| {
        let mut reply = serde_json::json!({"action": {
            "kind": "cast-with-resources", "source": codec.short_of(offer.source.as_str()).unwrap(),
            "slotTargets": [[first],[second]], "target": null, "chosenX": x,
            "payment": null, "resources": []
        }});
        if pay_kicker {
            reply["action"]["additional"] = serde_json::json!([{"index":0,"times":"1"}]);
        }
        let parsed = codec
            .expand_reply(&reply.to_string(), &snapshot.basis)
            .unwrap();
        auto_tap_plan_with_affordances(parsed.plan, snapshot, &aff, &snapshot.basis).0
    };
    let mut cases = vec![
        ("you", "opp", 18, "1", 3, false),
        ("opp", "you", 19, "1", 3, false),
        ("opp", "you", 19, "0", 2, false),
    ];
    if kicker {
        cases.push(("opp", "you", 19, "0", 3, true));
    }
    for (first, second, life, x, length, kicked) in cases {
        let AiActionPlan::CastBatch(commands) = choose(first, second, x, kicked) else {
            panic!("ordered spell requires a tap plan")
        };
        assert_eq!(commands.len(), length);
        let cast = scope.prepare_cast_batch(&commands).unwrap();
        assert_eq!(
            cast.state().execution().mana(SEAT_A, ManaType::Red),
            0.into()
        );
        let done = resolve(cast.state());
        assert_eq!(done.execution().life_total(SEAT_A), Some(&life.into()));
        assert_eq!(
            done.execution().life_total(SEAT_B),
            Some(&(37 - life).into())
        );
    }
    // A mismatched price or illegal target must not borrow the sample's taps.
    assert!(matches!(
        choose("you", "you", "1", false),
        AiActionPlan::Single(_)
    ));
    assert!(matches!(
        choose("you", "opp", "2", false),
        AiActionPlan::Single(_)
    ));
    assert!(matches!(
        choose("you", "opp", "1", true),
        AiActionPlan::Single(_)
    ));
}

#[test]
fn oversized_ordered_pairs_keep_every_controller_dependent_continuation() {
    use spellwake_engine::program::{ProgramKind, TargetSlotRelation};
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    // Retain the printed distinctness constraint and impose a second,
    // synthetic relation. A simple off-diagonal product is no longer valid.
    let ProgramKind::Spell(def) = &mut spell.kind else {
        panic!("spell")
    };
    let BodyTarget::MultiTarget(spec) = &mut def.body.target else {
        panic!("two slots")
    };
    assert!(
        spec.slots[1]
            .relations
            .contains(&TargetSlotRelation::DistinctFromSlot(0))
    );
    spec.slots[1]
        .relations
        .push(TargetSlotRelation::SameControllerAsSlot(0));
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    let controller = |id| if id < 34 { SEAT_B } else { SEAT_A };
    for id in 2..=35 {
        let seat = controller(id);
        cards.push(seed_card(
            id,
            seat,
            ObjectDestination::Battlefield { controller: seat },
            named(
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
                "Bear",
            ),
        ));
    }
    cards.extend((36..=55).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            named(
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                "Forest",
            ),
        )
    }));
    let (game, display) = fixture(cards, &[(ManaType::Red, 2)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert!(offer.use_slot_targets && slots[0].tuples.is_empty());
    let masks = &slots[0].second_target_masks;
    assert_eq!(masks.len(), 36);
    assert!(masks.iter().all(|row| row.len() == 2));
    let object = |n| {
        let card = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(n))
            .unwrap();
        PlayerTarget::Object {
            handle: scope.handle_of_object(card).unwrap(),
        }
    };
    let mut by_controller = BTreeMap::from([
        (
            PlayerTarget::Seat {
                seat_id: viewer_a(),
            },
            SEAT_A,
        ),
        (
            PlayerTarget::Seat {
                seat_id: viewer_b(),
            },
            SEAT_B,
        ),
    ]);
    by_controller.extend((2..=35).map(|id| (object(id), controller(id))));
    for slot in slots {
        assert!(slot.targets.iter().collect::<BTreeSet<_>>() == by_controller.keys().collect());
    }
    let attempt = |pair: Vec<Vec<PlayerTarget>>| {
        let mut action = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources { slot_targets, .. } = &mut action else {
            panic!("two slots")
        };
        *slot_targets = pair;
        propose_single(&scope, &action)
    };
    let mut accepted = Vec::new();
    for (i, a) in slots[0].targets.iter().enumerate() {
        for (j, b) in slots[1].targets.iter().enumerate() {
            let expected = a != b && by_controller[a] == by_controller[b];
            let offered = masks[i][j / 32] & (1 << (j % 32)) != 0;
            assert_eq!(offered, expected, "offer {i} -> {j}");
            let ok = attempt(vec![vec![a.clone()], vec![b.clone()]]).is_ok();
            assert_eq!(ok, expected, "cast {i} -> {j}");
            if ok {
                accepted.push([i, j]);
            }
        }
    }
    assert_eq!(accepted.len(), 33 * 32 + 3 * 2);
    assert!(attempt(vec![vec![object(35)]]).is_err());
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 2.into());
    for (a, b) in [(34, 35), (35, 34)] {
        let cast = attempt(vec![vec![object(a)], vec![object(b)]]).unwrap();
        let stack = cast.candidate().state();
        assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
        let done = resolve(stack);
        let board = done.execution().window().cards();
        for id in 2..=35 {
            let zone = board
                .get(board.current_identity(CardId(id)).unwrap())
                .unwrap()
                .zone();
            assert_eq!(
                zone,
                if id == a {
                    ObjectZone::Graveyard(SEAT_A)
                } else {
                    ObjectZone::Battlefield
                }
            );
        }
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_ORDERED_COVERAGE_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":accepted})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn ordered_triples_check_the_whole_prefix_at_each_x_power_limit() {
    verify_power_triples(false);
}

#[test]
fn ordered_triples_keep_late_picks_across_word_boundaries() {
    verify_power_triples(true);
}

fn verify_power_triples(wide: bool) {
    let last = if wide { 32 } else { 11 };
    let first_power = if wide { 3 } else { 7 };
    let max_x = if wide { 1 } else { 2 };
    use spellwake_engine::program::{
        ProgramKind, TargetRelationConstraint, TargetSlotRelation, ValueExpr,
    };
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    spell.x_mana_symbols = 1;
    let ProgramKind::Spell(def) = &mut spell.kind else {
        panic!("spell")
    };
    let BodyTarget::MultiTarget(spec) = &mut def.body.target else {
        panic!("slots")
    };
    let mut third = spec.slots[1].clone().with_condition_only();
    third.bind_to = spellwake_engine::toolbox::BindingId(600);
    third
        .relations
        .push(TargetSlotRelation::DistinctFromSlot(1));
    spec.slots.push(third);
    spec.constraints
        .push(TargetRelationConstraint::MaxTotalPower(Box::new(
            ValueExpr::chosen_x(),
        )));
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=last).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            named(
                Program::creature(
                    None,
                    i64::from(id >= first_power).into(),
                    2.into(),
                    BTreeSet::new(),
                ),
                "Bear",
            ),
        )
    }));
    let (game, display) = fixture(cards, &[(ManaType::Red, 2 + max_x)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    let object = |id| PlayerTarget::Object {
        handle: scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap(),
            )
            .unwrap(),
    };
    let mut domain = vec![
        PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
        PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
    ];
    domain.extend((2..=last).map(object));
    let prices = offer.x_choices.as_ref().unwrap();
    assert_eq!(prices.len(), max_x as usize + 1);
    let mut proofs = Vec::new();
    let surface = view.legal_surface().unwrap();
    for (x, price) in prices.iter().enumerate() {
        assert_eq!(price.x as usize, x);
        let slots = price.slots.as_ref().unwrap();
        let targets = &slots[0].targets;
        assert_eq!(
            targets.len(),
            if x == 0 {
                first_power as usize
            } else {
                domain.len()
            }
        );
        assert!(slots.iter().all(|s| s.targets == *targets));
        assert!(
            domain
                .iter()
                .take(targets.len())
                .all(|t| targets.contains(t))
        );
        let mut accepted = Vec::new();
        for (i, a) in domain.iter().enumerate() {
            for (j, b) in domain.iter().enumerate() {
                for (k, c) in domain.iter().enumerate() {
                    // Players and the leading zero-power creatures contribute no power.
                    let expected = i != j
                        && i != k
                        && j != k
                        && [i, j, k]
                            .into_iter()
                            .filter(|&n| n >= first_power as usize)
                            .count()
                            <= x;
                    let positions = [a, b, c].map(|p| targets.iter().position(|t| p == t));
                    if let [Some(first), Some(second), Some(last)] = positions {
                        let width = targets.len().div_ceil(32);
                        let bits = slots[0].third_target_masks
                            [(first * targets.len() + second) * width + last / 32];
                        assert_eq!(bits & (1 << (last % 32)) != 0, expected);
                        if expected {
                            accepted.push([first, second, last]);
                        }
                    } else {
                        assert!(!expected);
                    }
                    // Check every bit and submit every legal assignment. On
                    // the wide board probe representative illegal triples too.
                    if wide
                        && !expected
                        && !matches!([i, j, k], [0, 1, 32] | [32, 1, 32] | [32, 31, 0])
                    {
                        continue;
                    }
                    let mut action = surface.castable_spells[0].sample_action.clone().unwrap();
                    let PlayerAction::CastWithResources {
                        slot_targets,
                        chosen_x,
                        payment,
                        ..
                    } = &mut action
                    else {
                        panic!("cast")
                    };
                    *slot_targets = [a, b, c]
                        .into_iter()
                        .map(|target| vec![target.clone()])
                        .collect();
                    *chosen_x = Some(RulesCount::try_from(x.to_string()).unwrap());
                    payment.clone_from(&price.payment);
                    let result = propose_single(&scope, &action);
                    assert_eq!(result.is_ok(), expected, "x={x} {i}/{j}/{k}");
                    if let Ok(cast) = result {
                        let staged = cast.candidate().state();
                        assert_eq!(
                            staged.execution().mana(SEAT_A, ManaType::Red),
                            (max_x - x as i64).into()
                        );
                        if [i, j, k] == if wide { [32, 2, 1] } else { [11, 10, 6] } {
                            let done = resolve(staged);
                            let board = done.execution().window().cards();
                            for id in 2..=last {
                                assert_eq!(
                                    board
                                        .get(board.current_identity(CardId(id)).unwrap())
                                        .unwrap()
                                        .zone(),
                                    if id == last {
                                        ObjectZone::Graveyard(SEAT_B)
                                    } else {
                                        ObjectZone::Battlefield
                                    }
                                );
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(
            accepted.len(),
            if wide {
                [6, 546][x]
            } else {
                [210, 840, 1260][x]
            }
        );
        proofs.push(accepted);
    }
    let facts = view.facts(game.execution().creature_vocabulary()).unwrap();
    snapshot.validate(&facts).unwrap();
    if wide {
        assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 3.into());
        assert!(game.execution().window().entries().is_empty());
        if let Some(path) = std::env::var_os("SPELLWAKE_ORDERED_WIDE_OUTPUT") {
            std::fs::write(
                path,
                serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":proofs})).unwrap(),
            )
            .unwrap();
        }
        return;
    }
    for fault in 0..4 {
        let mut bad = snapshot.clone();
        let slots = bad.cast_offers.as_mut().unwrap()[0]
            .x_choices
            .as_mut()
            .unwrap()[2]
            .slots
            .as_mut()
            .unwrap();
        match fault {
            0 => slots[0].third_target_masks.clear(),
            1 => slots[0].third_target_masks[0] = 1,
            2 => slots[0].third_target_masks[1] |= 1 << 12,
            _ => slots[1].third_target_masks.push(1),
        }
        assert!(bad.validate(&facts).is_err());
    }
    let aff = PriorityAffordances::from_legal_surface(surface);
    let (prompt, codec) =
        crate::ai_runtime::compact::compact_prompt_with_affordances(snapshot, &aff, &[], None)
            .unwrap();
    assert!(prompt.contains("\"thirdTargetMasks\":"));
    let alias = |id| {
        let PlayerTarget::Object { handle } = object(id) else {
            unreachable!()
        };
        codec.short_of(handle.as_str()).unwrap().to_owned()
    };
    for (x, last, legal) in [("2", 6, true), ("2", 9, false), ("1", 6, false)] {
        let action = serde_json::json!({"action":{
            "kind":"cast-with-resources", "source":codec.short_of(offer.source.as_str()).unwrap(),
            "slotTargets":[[alias(11)],[alias(10)],[alias(last)]], "target":null,
            "resources":[], "payment":null, "chosenX":x
        }});
        let reply = codec
            .expand_reply(&action.to_string(), &snapshot.basis)
            .unwrap();
        let AiActionPlan::Single(command) =
            crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                reply.plan,
                snapshot,
                &aff,
                &snapshot.basis,
            )
            .0
        else {
            panic!("mana already floating")
        };
        let PlayerAction::CastWithResources { payment, .. } = &command.action else {
            panic!("cast")
        };
        assert_eq!(payment.is_some(), legal);
        assert_eq!(propose_single(&scope, &command.action).is_ok(), legal);
    }
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 4.into());
    assert!(game.execution().window().entries().is_empty());
    if let Some(path) = std::env::var_os("SPELLWAKE_ORDERED_POWER_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":proofs})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn three_distinct_slots_keep_every_prefix_and_the_last_required_target() {
    use spellwake_engine::program::{ProgramKind, TargetSlotRelation};
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    // Add a third target for the condition alone. The printed effects
    // still use slots zero and one, even if the required target is last.
    let ProgramKind::Spell(def) = &mut spell.kind else {
        panic!("spell")
    };
    let BodyTarget::MultiTarget(spec) = &mut def.body.target else {
        panic!("two slots")
    };
    let mut third = spec.slots[1].clone().with_condition_only();
    third.bind_to = spellwake_engine::toolbox::BindingId(600);
    third
        .relations
        .push(TargetSlotRelation::DistinctFromSlot(1));
    spec.slots.push(third);
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=10).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            named(
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
                "Bear",
            ),
        )
    }));
    cards.push(required_creature(11, SEAT_B, "Flagbearer"));
    let (game, display) = fixture(cards, &[(ManaType::Red, 2)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 3);
    assert!(offer.use_slot_targets && slots[0].distinct_slots);
    let object = |id| PlayerTarget::Object {
        handle: scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap(),
            )
            .unwrap(),
    };
    let mut expected = BTreeSet::from([
        PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
        PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
    ]);
    expected.extend((2..=11).map(object));
    let required = object(11);
    assert!(slots[0].require_each_of == vec![vec![required.clone()]]);
    let domain = &slots[0].targets;
    assert!(
        slots
            .iter()
            .all(|slot| slot.targets == *domain && slot.tuples.is_empty())
    );
    assert!(domain.iter().cloned().collect::<BTreeSet<_>>() == expected);
    let attempt = |triple: [&PlayerTarget; 3]| {
        let mut action = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources { slot_targets, .. } = &mut action else {
            panic!("three slots")
        };
        *slot_targets = triple.into_iter().map(|t| vec![t.clone()]).collect();
        propose_single(&scope, &action)
    };
    let mut accepted = Vec::new();
    for (i, a) in domain.iter().enumerate() {
        for (j, b) in domain.iter().enumerate() {
            for (k, c) in domain.iter().enumerate() {
                let legal = i != j && j != k && i != k && [a, b, c].contains(&&required);
                let ok = attempt([a, b, c]).is_ok();
                assert_eq!(ok, legal, "cast {i}/{j}/{k}");
                if ok {
                    accepted.push([i, j, k]);
                }
            }
        }
    }
    assert_eq!(accepted.len(), 3 * 11 * 10);
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    let snapshot = view.snapshot();
    let (prompt, codec) =
        crate::ai_runtime::compact::compact_prompt_with_affordances(snapshot, &aff, &[], None)
            .unwrap();
    assert!(prompt.contains("\"distinctSlots\":true"));
    let alias = |id| {
        let PlayerTarget::Object { handle } = object(id) else {
            unreachable!()
        };
        codec.short_of(handle.as_str()).unwrap().to_owned()
    };
    for id in [9, 8, 11] {
        let reply = serde_json::json!({"action": {
            "kind": "cast-with-resources", "source": codec.short_of(offer.source.as_str()).unwrap(),
            "slotTargets": [[alias(10)],[alias(9)],[alias(id)]], "target": null, "payment": null, "resources": []
        }});
        let parsed = codec
            .expand_reply(&reply.to_string(), &snapshot.basis)
            .unwrap();
        let AiActionPlan::Single(command) =
            crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                parsed.plan,
                snapshot,
                &aff,
                &snapshot.basis,
            )
            .0
        else {
            panic!("mana already floating")
        };
        let PlayerAction::CastWithResources { payment, .. } = &command.action else {
            panic!("cast")
        };
        assert_eq!(payment.is_some(), id == 11);
        assert_eq!(propose_single(&scope, &command.action).is_ok(), id == 11);
    }
    let cast = attempt([&object(10), &object(9), &required]).unwrap();
    let stack = cast.candidate().state();
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
    let done = resolve(stack);
    let board = done.execution().window().cards();
    for id in 2..=11 {
        let zone = board
            .get(board.current_identity(CardId(id)).unwrap())
            .unwrap()
            .zone();
        assert_eq!(
            zone,
            if id == 10 {
                ObjectZone::Graveyard(SEAT_B)
            } else {
                ObjectZone::Battlefield
            }
        );
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_ORDERED_TRIPLE_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":accepted})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn ordered_triple_reserves_the_only_opponent_and_spends_the_chosen_card() {
    use spellwake_engine::{
        activated::ExtraActivationCost,
        program::{
            AdditionalCastCost, ObjectFilter, ProgramKind, SingleTargetKind, TargetSlotRelation,
        },
    };
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    spell
        .additional_cast_costs
        .push(AdditionalCastCost::KickerExtra {
            mana: ManaCost::one(ManaType::Red),
            extra: vec![ExtraActivationCost::DiscardCards {
                count: std::num::NonZeroU8::new(1),
                filter: ObjectFilter::creature(),
                distinct_names: false,
                whole_hand: false,
                random: false,
            }],
        });
    let ProgramKind::Spell(def) = &mut spell.kind else {
        panic!("spell")
    };
    let BodyTarget::MultiTarget(spec) = &mut def.body.target else {
        panic!("two slots")
    };
    let mut third = spec.slots[1].clone().with_condition_only();
    third.bind_to = spellwake_engine::toolbox::BindingId(600);
    third.kind = SingleTargetKind::SINGLE_OPPONENT;
    third
        .relations
        .push(TargetSlotRelation::DistinctFromSlot(1));
    spec.slots.push(third);
    let bear = named(
        Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        "Bear",
    );
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=33).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            bear.clone(),
        )
    }));
    cards.extend((34..=35).map(|id| seed_card(id, SEAT_A, ObjectDestination::Hand, bear.clone())));
    let (game, display) = fixture(cards, &[(ManaType::Red, 3)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = view
        .snapshot()
        .cast_offers
        .as_ref()
        .unwrap()
        .iter()
        .find(|o| o.cost_options.is_some())
        .unwrap();
    let prices = offer.cost_options.as_ref().unwrap();
    assert_eq!(prices.len(), 2);
    let price = prices.iter().find(|p| !p.additional.is_empty()).unwrap();
    let slots = price.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 3);
    assert!(price.use_slot_targets && slots[0].distinct_slots);
    let handle = |id| {
        scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap(),
            )
            .unwrap()
    };
    let obj = |id| PlayerTarget::Object { handle: handle(id) };
    let opponent = PlayerTarget::Seat {
        seat_id: viewer_b(),
    };
    let mut expected = BTreeSet::from([
        PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
        opponent.clone(),
    ]);
    expected.extend((2..=33).map(obj));
    for slot in &slots[..2] {
        assert!(slot.targets.iter().cloned().collect::<BTreeSet<_>>() == expected);
    }
    assert!(slots[2].targets == vec![opponent.clone()]);
    assert!(
        price.candidates.iter().cloned().collect::<BTreeSet<_>>()
            == BTreeSet::from([handle(34), handle(35)])
    );
    let attempt = |chosen: Vec<&PlayerTarget>, spent: Option<u64>| {
        let mut action = cast(&offer.source, price);
        let PlayerAction::CastWithResources {
            slot_targets,
            resources,
            ..
        } = &mut action
        else {
            panic!("cast")
        };
        *slot_targets = chosen.into_iter().map(|t| vec![t.clone()]).collect();
        *resources = spent
            .into_iter()
            .map(|id| PlayerCastResource::ExtraCost { source: handle(id) })
            .collect();
        propose_single(&scope, &action)
    };
    let mut accepted = Vec::new();
    for (i, a) in slots[0].targets.iter().enumerate() {
        for (j, b) in slots[1].targets.iter().enumerate() {
            let legal = a != b && a != &opponent && b != &opponent;
            let ok = attempt(vec![a, b, &opponent], Some(35)).is_ok();
            assert_eq!(ok, legal, "cast {i}/{j}/0");
            if ok {
                accepted.push([i, j, 0]);
            }
        }
    }
    assert_eq!(accepted.len(), 33 * 32);
    assert!(attempt(vec![&obj(33), &obj(32)], Some(35)).is_err());
    assert!(attempt(vec![&obj(33), &obj(32), &obj(31)], Some(35)).is_err());
    for bad in [None, Some(1), Some(33)] {
        assert!(attempt(vec![&obj(33), &obj(32), &opponent], bad).is_err());
    }
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 3.into());
    assert!(game.execution().window().entries().is_empty());
    let snapshot = view.snapshot();
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    let (prompt, codec) =
        crate::ai_runtime::compact::compact_prompt_with_affordances(snapshot, &aff, &[], None)
            .unwrap();
    assert!(prompt.contains("\"resourceSources\":"));
    let alias = |id| codec.short_of(handle(id).as_str()).unwrap().to_owned();
    for id in [33, 34, 35] {
        let reply = serde_json::json!({"action": {
            "kind": "cast-with-resources", "source": codec.short_of(offer.source.as_str()).unwrap(),
            "slotTargets": [[alias(33)],[alias(32)],["opp"]], "target": null, "payment": null,
            "additional":price.additional,"resources":[{"kind":"extra-cost","source":alias(id)}]
        }});
        let parsed = codec
            .expand_reply(&reply.to_string(), &snapshot.basis)
            .unwrap();
        let AiActionPlan::Single(command) =
            crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                parsed.plan,
                snapshot,
                &aff,
                &snapshot.basis,
            )
            .0
        else {
            panic!("mana already floating")
        };
        let PlayerAction::CastWithResources { payment, .. } = &command.action else {
            panic!("cast")
        };
        assert_eq!(payment.is_some(), id != 33);
        assert_eq!(propose_single(&scope, &command.action).is_ok(), id != 33);
    }
    for id in [34, 35] {
        let cast = attempt(vec![&obj(33), &obj(32), &opponent], Some(id)).unwrap();
        let stack = cast.candidate().state();
        assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
        let done = resolve(stack);
        let board = done.execution().window().cards();
        for n in 2..=35 {
            let zone = board
                .get(board.current_identity(CardId(n)).unwrap())
                .unwrap()
                .zone();
            assert_eq!(
                zone,
                if n == 33 {
                    ObjectZone::Graveyard(SEAT_B)
                } else if n == id {
                    ObjectZone::Graveyard(SEAT_A)
                } else if n >= 34 {
                    ObjectZone::Hand(SEAT_A)
                } else {
                    ObjectZone::Battlefield
                }
            );
        }
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_ORDERED_RESOURCE_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(
                &serde_json::json!({"offer":offer,"accepted":accepted,"resource":handle(35)}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn ordered_chain_prunes_dead_second_choices_before_showing_the_first() {
    use spellwake_engine::program::{ProgramKind, SingleTargetKind, TargetSlotRelation};
    let mut spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    let ProgramKind::Spell(def) = &mut spell.kind else {
        panic!("spell")
    };
    let BodyTarget::MultiTarget(spec) = &mut def.body.target else {
        panic!("two slots")
    };
    // Only the first two choices must differ. The third must be an opponent
    // who controls the second, and may legitimately repeat the first.
    let mut third = spec.slots[1].clone().with_condition_only();
    third.bind_to = spellwake_engine::toolbox::BindingId(600);
    third.kind = SingleTargetKind::SINGLE_OPPONENT;
    third.relations = vec![TargetSlotRelation::SameControllerAsSlot(1)];
    spec.slots.push(third);
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=33).map(|id| {
        let owner = if id == 2 { SEAT_A } else { SEAT_B };
        seed_card(
            id,
            owner,
            ObjectDestination::Battlefield { controller: owner },
            named(
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
                "Bear",
            ),
        )
    }));
    let (game, display) = fixture(cards, &[(ManaType::Red, 2)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 3);
    assert!(offer.use_slot_targets && !slots[0].distinct_slots);
    let obj = |id| PlayerTarget::Object {
        handle: scope
            .handle_of_object(
                game.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(id))
                    .unwrap(),
            )
            .unwrap(),
    };
    let opponent = PlayerTarget::Seat {
        seat_id: viewer_b(),
    };
    let mut expected_second = BTreeSet::from([opponent.clone()]);
    expected_second.extend((3..=33).map(obj));
    let mut expected_first = expected_second.clone();
    expected_first.extend([
        obj(2),
        PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
    ]);
    assert!(slots[0].targets.iter().cloned().collect::<BTreeSet<_>>() == expected_first);
    assert!(slots[1].targets.iter().cloned().collect::<BTreeSet<_>>() == expected_second);
    assert!(slots[2].targets == vec![opponent.clone()]);
    assert_eq!(slots[0].second_target_masks.len(), 34);
    assert_eq!(slots[1].second_target_masks, vec![vec![1]; 32]);
    let facts = view.facts(game.execution().creature_vocabulary()).unwrap();
    view.snapshot().validate(&facts).unwrap();
    for defect in 0..5 {
        let mut invalid = view.snapshot().clone();
        let chain = invalid.cast_offers.as_mut().unwrap()[0]
            .slots
            .as_mut()
            .unwrap();
        match defect {
            0 => chain[1].second_target_masks.clear(),
            1 => chain[1].second_target_masks[0][0] = 2,
            2 => chain[0].second_target_masks[0][0] = 0,
            3 => chain[2].second_target_masks.push(vec![1]),
            _ => chain[0].distinct_slots = true,
        }
        assert!(invalid.validate(&facts).is_err());
    }
    let snapshot = view.snapshot();
    let aff = PriorityAffordances::from_legal_surface(view.legal_surface().unwrap());
    let (prompt, codec) =
        crate::ai_runtime::compact::compact_prompt_with_affordances(snapshot, &aff, &[], None)
            .unwrap();
    assert!(prompt.contains("\"links\":"));
    let PlayerTarget::Object { handle } = obj(33) else {
        unreachable!()
    };
    let alias = codec.short_of(handle.as_str()).unwrap();
    for (first, last, legal) in [
        ("opp", "opp", true),
        ("opp", "you", false),
        (alias, "opp", false),
    ] {
        let reply = serde_json::json!({"action":{
            "kind":"cast-with-resources", "source":codec.short_of(offer.source.as_str()).unwrap(),
            "slotTargets":[[first],[alias],[last]],"target":null,"payment":null,"resources":[]
        }});
        let parsed = codec
            .expand_reply(&reply.to_string(), &snapshot.basis)
            .unwrap();
        let AiActionPlan::Single(command) =
            crate::ai_runtime::affordances::auto_tap_plan_with_affordances(
                parsed.plan,
                snapshot,
                &aff,
                &snapshot.basis,
            )
            .0
        else {
            panic!("floating mana")
        };
        let PlayerAction::CastWithResources { payment, .. } = &command.action else {
            panic!("cast")
        };
        assert_eq!(payment.is_some(), legal);
        assert_eq!(propose_single(&scope, &command.action).is_ok(), legal);
    }
    let attempt = |chosen: Vec<&PlayerTarget>| {
        let mut action = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources { slot_targets, .. } = &mut action else {
            panic!("cast")
        };
        *slot_targets = chosen.into_iter().map(|t| vec![t.clone()]).collect();
        propose_single(&scope, &action)
    };
    let mut accepted = Vec::new();
    for (i, a) in slots[0].targets.iter().enumerate() {
        for b in &expected_first {
            let legal = a != b && expected_second.contains(b);
            let ok = attempt(vec![a, b, &opponent]).is_ok();
            assert_eq!(ok, legal);
            if let Some(j) = slots[1].targets.iter().position(|t| t == b) {
                assert_eq!(slots[0].second_target_masks[i][0] & (1 << j) != 0, legal);
                if ok {
                    accepted.push([i, j, 0]);
                }
            } else {
                assert!(!ok);
            }
        }
    }
    assert_eq!(accepted.len(), 33 * 32);
    assert!(attempt(vec![&obj(33), &obj(32)]).is_err());
    assert!(attempt(vec![&obj(33), &obj(2), &opponent]).is_err());
    let cast = attempt(vec![&opponent, &obj(33), &opponent]).unwrap();
    let stack = cast.candidate().state();
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
    let done = resolve(stack);
    assert_eq!(done.execution().life_total(SEAT_B), Some(&18.into()));
    let board = done.execution().window().cards();
    for n in 2..=33 {
        assert_eq!(
            board
                .get(board.current_identity(CardId(n)).unwrap())
                .unwrap()
                .zone(),
            ObjectZone::Battlefield
        );
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_ORDERED_CHAIN_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":accepted})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn fixed_products_retain_late_rows_and_bound_oversized_domains() {
    let seats = |count| {
        (1..=count)
            .map(|id| PlayerTarget::Seat {
                seat_id: Uuid::from_u128(id),
            })
            .collect::<Vec<_>>()
    };
    let rows = |slots: &[Vec<PlayerTarget>], distinct| {
        let mut search = target_search::PlanSearch::fixed(slots, distinct);
        let mut out = vec![];
        loop {
            let page = search.page(113);
            out.extend(
                page.rows
                    .into_iter()
                    .map(|groups| groups.into_iter().flatten().collect::<Vec<_>>()),
            );
            if page.complete {
                return out;
            }
        }
    };
    for slots in [vec![seats(25), seats(2)], vec![seats(5); 3]] {
        let rows = rows(&slots, false);
        assert_eq!(rows.len(), slots.iter().map(Vec::len).product::<usize>());
        assert_eq!(rows.iter().collect::<BTreeSet<_>>().len(), rows.len());
        assert!(
            rows.last()
                .unwrap()
                .iter()
                .zip(&slots)
                .all(|(target, slot)| Some(target) == slot.last())
        );
    }
    // Three separate groups use the announcement-plan route. The old
    // sampled frontier discarded valid orders even on seven candidates.
    let domains = vec![seats(7); 3];
    let plans = rows(&domains, false)
        .into_iter()
        .map(|row| row.into_iter().map(|t| vec![t]).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    assert_eq!(plans.len(), 343);
    for a in &domains[0] {
        for b in &domains[1] {
            for c in &domains[2] {
                assert!(plans.contains(&vec![vec![a.clone()], vec![b.clone()], vec![c.clone()]]));
            }
        }
    }
    let domain = seats(32);
    let pairs = rows(&[domain.clone(), domain.clone()], true);
    assert_eq!(pairs.len(), 32 * 31);
    assert!(pairs.iter().all(|row| row[0] != row[1]));
    assert!(pairs.contains(&vec![domain[30].clone(), domain[31].clone()]));
    let mut large = target_search::PlanSearch::fixed(&vec![seats(1000); 8], false);
    let page = large.page(256);
    assert!(!page.complete && !page.rows.is_empty());
    assert!(large.page(256).rows.first() != page.rows.last());
}

#[test]
fn fixed_pairs_keep_every_distinct_ordered_completion() {
    let spell = compile(vec![face(
        "Arc Trail",
        "Sorcery",
        "{1}{R}",
        "Arc Trail deals 2 damage to any target and 1 damage to any other target.",
        None,
    )]);
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    cards.extend((2..=12).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            named(
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
                "Bear",
            ),
        )
    }));
    // Twenty off-zone creatures cannot receive damage. Counting them would
    // push the raw 33 x 32 product beyond the wire budget and drop late pairs.
    let decoy = named(
        Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        "Bear",
    );
    cards.extend(
        (13..=32).map(|id| seed_card(id, SEAT_A, ObjectDestination::Graveyard, decoy.clone())),
    );
    // Lands are visible battlefield objects too. They cannot be damaged,
    // so they must not spend the pair budget before the legal creatures.
    cards.extend((33..=52).map(|id| {
        seed_card(
            id,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            named(
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                "Forest",
            ),
        )
    }));
    let (game, display) = fixture(cards, &[(ManaType::Red, 2)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 2);
    let mut targets = vec![
        PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
        PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
    ];
    targets.extend((2..=12).map(|n| {
        let object = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(n))
            .unwrap();
        PlayerTarget::Object {
            handle: scope.handle_of_object(object).unwrap(),
        }
    }));
    let quote = &slots[0].tuples;
    let sample = view.legal_surface().unwrap().castable_spells[0]
        .sample_action
        .as_ref()
        .unwrap();
    for first in &targets {
        for second in &targets {
            let pair = vec![first.clone(), second.clone()];
            let mut action = sample.clone();
            let PlayerAction::CastWithResources {
                slot_targets,
                fixed_targets,
                ..
            } = &mut action
            else {
                panic!("expected two targeting clauses")
            };
            if offer.use_slot_targets {
                *slot_targets = vec![vec![first.clone()], vec![second.clone()]];
            } else {
                *fixed_targets = pair.clone();
            }
            let valid = first != second;
            assert_eq!(propose_single(&scope, &action).is_ok(), valid);
            assert_eq!(quote.contains(&pair), valid);
        }
    }
    assert_eq!(quote.len(), targets.len() * (targets.len() - 1));
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 2.into());
}
