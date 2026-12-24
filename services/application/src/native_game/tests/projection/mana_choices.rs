use super::*;
use spellwake_engine::mana::ManaSacrificeCost;

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn restricted_mana_funds_only_compatible_paid_mana_abilities_and_bundles() {
    use spellwake_engine::mana::ManaRestriction;
    let fixed = ManaOutput::Fixed([(ManaType::Blue, 1.into()), (ManaType::Red, 1.into())].into());
    for output in [fixed, ManaOutput::TwoColors { distinct: true }] {
        let bundled = matches!(output, ManaOutput::TwoColors { .. });
        for restriction in [
            ManaRestriction::NotNonartifactSpell,
            ManaRestriction::CreatureSpell,
        ] {
            let legal = restriction == ManaRestriction::NotNonartifactSpell;
            let mut producer = Program::artifact(None, vec![]);
            producer.mana.push(ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed([(ManaType::Colourless, 1.into())].into())
                    .restricted(restriction),
            });
            let mut converter = Program::artifact(None, vec![]);
            converter.mana.push(ManaAbility {
                id: ManaAbilityId(0),
                output: output.clone().paid(ManaCost::generic(1.into())),
            });
            let field = ObjectDestination::Battlefield { controller: A };
            let initial = main_state(vec![
                card(1, A, field, producer),
                card(2, A, field, converter),
            ]);
            let funded = bridged(&initial, viewer_a(), |view| PlayerAction::ActivateMana {
                source: view
                    .issue(NativeReference::Object(object(&initial, 1)))
                    .unwrap(),
                ability: view
                    .issue(NativeReference::ManaAbility {
                        source: object(&initial, 1),
                        ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                    })
                    .unwrap(),
            });
            assert_eq!(funded.execution().mana(A, ManaType::Colourless), 1.into());
            assert_eq!(
                funded
                    .execution()
                    .unrestricted_mana(A, ManaType::Colourless),
                0.into()
            );
            let mut viewer = scope(&funded, viewer_a());
            let snapshot = project_test(&mut viewer).unwrap();
            if !legal {
                assert!(snapshot.action_offers.is_empty());
                continue;
            }
            assert_eq!(snapshot.action_offers.len(), if bundled { 10 } else { 1 });
            for offer in &snapshot.action_offers {
                let mut bare = offer.action.clone();
                let payment = match &mut bare {
                    PlayerAction::ActivateManaWithPayment { payment, .. } if !bundled => payment,
                    PlayerAction::ActivateHybridMana { payment, .. } if bundled => payment,
                    _ => panic!("expected paid mana offer"),
                };
                assert_eq!(payment.restricted_mana.len(), 1);
                payment.restricted_mana.clear();
                assert!(viewer.propose(&command(&viewer, bare)).is_err());
                let prepared = viewer
                    .propose(&command(&viewer, offer.action.clone()))
                    .unwrap();
                super::super::input_codec::verify(&viewer, &prepared);
                let paid = prepared.into_parts().3.into_state();
                assert_eq!(paid.execution().mana(A, ManaType::Colourless), 0.into());
                assert!(paid.execution().restricted_mana().is_empty());
                for color in ManaOutput::all_colors() {
                    let expected = match &offer.action {
                        PlayerAction::ActivateHybridMana { bundle, .. } => {
                            bundle.spend.iter().any(|item| {
                                item.color
                                    == crate::native_game::legal_surface::wire_mana_color(color)
                            })
                        }
                        _ => matches!(color, ManaType::Blue | ManaType::Red),
                    };
                    assert_eq!(paid.execution().mana(A, color), i64::from(expected).into());
                }
            }
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn paid_mana_activation_combines_only_the_two_eligible_late_lots() {
    use spellwake_engine::mana::ManaRestriction;
    let field = ObjectDestination::Battlefield { controller: A };
    for reverse in [false, true] {
        let mut restrictions = [
            ManaRestriction::PlaneswalkerSpell,
            ManaRestriction::ColorlessSpell,
            ManaRestriction::CommanderSpell,
            ManaRestriction::NoncreatureSpell,
            ManaRestriction::CreatureSpell,
            ManaRestriction::InstantOrSorcerySpell,
            ManaRestriction::ArtifactAbility,
            ManaRestriction::ActivatedAbility,
        ];
        if reverse {
            restrictions.reverse();
        }
        let mut cards: Vec<_> = restrictions
            .into_iter()
            .enumerate()
            .map(|(index, rule)| {
                let mut producer = Program::artifact(None, vec![]);
                producer.mana.push(ManaAbility {
                    id: ManaAbilityId(0),
                    output: ManaOutput::Fixed([(ManaType::Colourless, 1.into())].into())
                        .restricted(rule),
                });
                card(index as u64 + 1, A, field, producer)
            })
            .collect();
        let mut converter = Program::artifact(None, vec![]);
        converter.mana.push(ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::Fixed([(ManaType::Blue, 3.into())].into())
                .paid(ManaCost::generic(2.into())),
        });
        cards.push(card(9, A, field, converter));
        // The same input restriction must work on an ordinary stack ability.
        let ordinary = Program::artifact(
            None,
            vec![ActivatedAbility {
                id: ActivatedAbilityId(1),
                mana_cost: ManaCost::generic(2.into()),
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(
                        spellwake_engine::toolbox::AdjustLifeSpec::gain(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                spellwake_engine::program::ResolvingPlayer::Controller,
                            ),
                            spellwake_engine::program::ValueExpr::literal(1),
                        ),
                    ))],
                ),
            }],
        );
        cards.push(card(10, A, field, ordinary));
        let mut state = main_state(cards);
        for index in 1..=8 {
            let source = object(&state, index);
            state = bridged(&state, viewer_a(), |scope| PlayerAction::ActivateMana {
                source: scope.issue(NativeReference::Object(source)).unwrap(),
                ability: scope
                    .issue(NativeReference::ManaAbility {
                        source,
                        ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                    })
                    .unwrap(),
            });
        }
        let mut viewer = scope(&state, viewer_a());
        let snapshot = project_test(&mut viewer).unwrap();
        assert_eq!(state.execution().restricted_mana().len(), 8);
        let source = object(&state, 10);
        let ability = snapshot
            .visible_objects
            .iter()
            .find(|o| viewer.object(&o.handle).ok() == Some(source))
            .unwrap()
            .abilities
            .iter()
            .find(|ab| ab.activation.is_some())
            .expect("ordinary activation must remain payable");
        let price = ability.activation.as_ref().unwrap();
        let payment = price.payment.as_ref().unwrap();
        assert_eq!(payment.restricted_mana.len(), 2);
        let activate = |payment| {
            command(
                &viewer,
                PlayerAction::ActivateUntargetedAbility {
                    source: price.source.clone(),
                    ability: ability.handle.clone(),
                    payment: Some(payment),
                },
            )
        };
        let mut short = payment.clone();
        short.restricted_mana.pop();
        assert!(viewer.propose(&activate(short)).is_err());
        let accepted = viewer.propose(&activate(payment.clone())).unwrap();
        super::super::input_codec::verify(&viewer, &accepted);
        let paid = accepted.into_parts().3.into_state();
        assert_eq!(paid.execution().mana(A, ManaType::Colourless), 6.into());
        assert_eq!(paid.execution().restricted_mana().len(), 6);
        assert_eq!(paid.execution().window().entries().len(), 1);
        assert_eq!(state.execution().mana(A, ManaType::Colourless), 8.into());
        let [offer] = snapshot.action_offers.as_slice() else {
            panic!("missing exact paid activation")
        };
        let mut invalid = offer.action.clone();
        let PlayerAction::ActivateManaWithPayment { payment, .. } = &mut invalid else {
            panic!("expected a paid activation")
        };
        assert_eq!(payment.restricted_mana.len(), 2);
        payment.restricted_mana.pop();
        assert!(viewer.propose(&command(&viewer, invalid)).is_err());
        assert_eq!(state.execution().mana(A, ManaType::Colourless), 8.into());
        let prepared = viewer
            .propose(&command(&viewer, offer.action.clone()))
            .unwrap();
        super::super::input_codec::verify(&viewer, &prepared);
        let result = prepared.into_parts().3.into_state();
        assert_eq!(result.execution().mana(A, ManaType::Blue), 3.into());
        assert_eq!(result.execution().mana(A, ManaType::Colourless), 6.into());
        assert_eq!(result.execution().restricted_mana().len(), 6);
        for rule in [
            ManaRestriction::ActivatedAbility,
            ManaRestriction::ArtifactAbility,
        ] {
            assert!(!result.execution().restricted_mana().contains_key(&(
                A,
                ManaType::Colourless,
                rule
            )));
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn large_mana_bundles_round_trip_beyond_both_enumeration_limits() {
    use spellwake_engine::mana::SpecialColorYield;
    let mut producer = Program::artifact(None, vec![]);
    producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::SpecialColor(SpecialColorYield::ColorCombination {
            colors: ManaOutput::all_colors(),
            amount: 40,
        }),
    });
    let state = main_state(vec![card(
        1,
        A,
        ObjectDestination::Battlefield { controller: A },
        producer,
    )]);
    let mut viewer = scope(&state, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let [offer] = snapshot.action_offers.as_slice() else {
        panic!("expected a single variable bundle")
    };
    let range = offer.mana_bundle.as_ref().unwrap();
    assert_eq!(range.colors.len(), 5);
    assert_eq!(String::from(range.maximum.clone()), "40");
    assert_eq!(range.minimum, range.maximum);
    if let Some(path) = std::env::var_os("SPELLWAKE_MANA_BUNDLE_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    }
    let mut action = offer.action.clone();
    for (kind, amount, legal) in [
        (ManaType::Green, 39, false),
        (ManaType::Green, 41, false),
        (ManaType::Colourless, 40, false),
        (ManaType::Green, 40, true),
    ] {
        let PlayerAction::ActivateManaWithBundle { bundle, .. } = &mut action else {
            panic!("missing bundle")
        };
        bundle.spend[0].color = crate::native_game::legal_surface::wire_mana_color(kind);
        bundle.spend[0].amount =
            crate::player_wire::RulesCount::try_from(amount.to_string()).unwrap();
        let result = viewer.propose(&command(&viewer, action.clone()));
        assert_eq!(result.is_ok(), legal);
        assert_eq!(state.execution().mana(A, ManaType::Green), 0.into());
        if let Ok(prepared) = result {
            super::super::input_codec::verify(&viewer, &prepared);
            let paid = prepared.into_parts().3.into_state();
            assert_eq!(paid.execution().mana(A, ManaType::Green), 40.into());
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn dynamic_mana_bundle_uses_post_payment_power_and_reserved_lots() {
    use spellwake_engine::characteristics::{
        ControllerSelector, NumericExpression, NumericPair, PermanentSelector, StaticAbilityId,
        StaticContinuousAbility, StaticPart, StaticParts, StaticPlayerStat,
    };
    use spellwake_engine::mana::{DynamicManaYield, ManaRestriction};
    for (restricted, flexible) in [(false, false), (true, false), (false, true), (true, true)] {
        // The creature starts at 2, grows to 3 when the producer adds one
        // green, and drops back to 2 as the converter spends that exact lot.
        let mut creature = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
        let green = NumericExpression::PlayerStat(StaticPlayerStat::ManaInPool(ManaType::Green));
        creature.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
            id: StaticAbilityId(0),
            selector: PermanentSelector {
                controller: ControllerSelector::SourceItself,
                ..Default::default()
            },
            parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
                power: green.clone(),
                toughness: green,
            })]),
        }));
        let mut producer = Program::artifact(None, vec![]);
        let output = if flexible {
            ManaOutput::Fixed([(ManaType::Green, 1.into()), (ManaType::Red, 1.into())].into())
        } else {
            ManaOutput::Fixed([(ManaType::Green, 1.into())].into())
        };
        producer.mana.push(ManaAbility {
            id: ManaAbilityId(0),
            output: if restricted {
                output.restricted(ManaRestriction::NotNonartifactSpell)
            } else {
                output
            },
        });
        let mut converter = Program::artifact(None, vec![]);
        converter.mana.push(ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::Dynamic(DynamicManaYield::GreatestCreaturePower)
                .paid(ManaCost::generic(1.into())),
        });
        let field = ObjectDestination::Battlefield { controller: A };
        let initial = main_state(vec![
            card(1, A, field, producer),
            card(2, A, field, converter),
            card(3, A, field, creature),
        ]);
        let funded = bridged(&initial, viewer_a(), |view| PlayerAction::ActivateMana {
            source: view
                .issue(NativeReference::Object(object(&initial, 1)))
                .unwrap(),
            ability: view
                .issue(NativeReference::ManaAbility {
                    source: object(&initial, 1),
                    ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                })
                .unwrap(),
        });
        let power = |state: &GameState| {
            state
                .execution()
                .evaluated_characteristics_shared()
                .unwrap()
                .get(object(state, 3))
                .unwrap()
                .power_toughness
                .as_ref()
                .unwrap()
                .derived
                .power
                .clone()
        };
        assert_eq!(power(&funded), 3.into());
        let mut viewer = scope(&funded, viewer_a());
        let snapshot = project_test(&mut viewer).unwrap();
        let [offer] = snapshot.action_offers.as_slice() else {
            panic!("expected the paid converter")
        };
        assert_eq!(offer.quote_mana_output, flexible);
        if flexible {
            verify_paid_output(&viewer, &snapshot, &funded, restricted);
            continue;
        }
        let range = offer.mana_bundle.as_ref().unwrap();
        assert_eq!(range.colors.len(), 5);
        assert_eq!(String::from(range.minimum.clone()), "2");
        assert_eq!(range.minimum, range.maximum);
        let mut action = offer.action.clone();
        for (amount, legal) in [(3, false), (1, false), (2, true)] {
            let PlayerAction::ActivateHybridMana {
                bundle, payment, ..
            } = &mut action
            else {
                panic!("expected an explicit input and output")
            };
            assert_eq!(payment.restricted_mana.len(), usize::from(restricted));
            bundle.spend[0].color = crate::player_wire::ManaColor::Red;
            bundle.spend[0].amount =
                crate::player_wire::RulesCount::try_from(amount.to_string()).unwrap();
            let result = viewer.propose(&command(&viewer, action.clone()));
            assert_eq!(result.is_ok(), legal);
            assert_eq!(funded.execution().mana(A, ManaType::Green), 1.into());
            assert_eq!(funded.execution().mana(A, ManaType::Red), 0.into());
            if let Ok(prepared) = result {
                super::super::input_codec::verify(&viewer, &prepared);
                let paid = prepared.into_parts().3.into_state();
                assert_eq!(paid.execution().mana(A, ManaType::Green), 0.into());
                assert_eq!(paid.execution().mana(A, ManaType::Red), 2.into());
                assert_eq!(power(&paid), 2.into());
            }
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn generic_mana_input_reaches_every_allocation_without_a_product_of_offers() {
    let field = ObjectDestination::Battlefield { controller: A };
    let mut producer = Program::artifact(None, vec![]);
    producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(
            ManaOutput::all_colors()
                .into_iter()
                .map(|c| (c, 6.into()))
                .collect(),
        ),
    });
    let mut converter = Program::artifact(None, vec![]);
    converter.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Colourless, 1.into())].into())
            .paid(ManaCost::generic(6.into())),
    });
    let first = main_state(vec![
        card(1, A, field, producer),
        card(2, A, field, converter),
    ]);
    let source = object(&first, 1);
    let state = bridged(&first, viewer_a(), |scope| PlayerAction::ActivateMana {
        source: scope.issue(NativeReference::Object(source)).unwrap(),
        ability: scope
            .issue(NativeReference::ManaAbility {
                source,
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            })
            .unwrap(),
    });
    let mut viewer = scope(&state, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let [offer] = snapshot.action_offers.as_slice() else {
        panic!("one allocation domain")
    };
    assert_eq!(offer.mana_inputs.len(), 5);
    for band in &offer.mana_inputs {
        assert_eq!(String::from(band.minimum.clone()), "0");
        assert_eq!(String::from(band.maximum.clone()), "6");
    }
    let mut count = 0;
    for w in 0..=6 {
        for u in 0..=6 - w {
            for b in 0..=6 - w - u {
                for r in 0..=6 - w - u - b {
                    let amounts = [w, u, b, r, 6 - w - u - b - r];
                    let mut action = offer.action.clone();
                    let PlayerAction::ActivateManaWithPayment { payment, .. } = &mut action else {
                        panic!("missing mana input")
                    };
                    payment.spend = amounts
                        .into_iter()
                        .zip(&offer.mana_inputs)
                        .filter(|(n, _)| *n > 0)
                        .map(|(n, row)| crate::player_wire::ManaSpend {
                            color: row.color,
                            amount: crate::player_wire::RulesCount::try_from(n.to_string())
                                .unwrap(),
                        })
                        .collect();
                    let paid = viewer
                        .propose(&command(&viewer, action))
                        .unwrap()
                        .into_parts()
                        .3
                        .into_state();
                    for (n, row) in amounts.into_iter().zip(&offer.mana_inputs) {
                        let kind = ManaType::ALL
                            .into_iter()
                            .find(|&kind| {
                                crate::native_game::legal_surface::wire_mana_color(kind)
                                    == row.color
                            })
                            .unwrap();
                        assert_eq!(paid.execution().mana(A, kind), (6i64 - n).into());
                    }
                    assert_eq!(paid.execution().mana(A, ManaType::Colourless), 1.into());
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, 210);
    if let Some(path) = std::env::var_os("SPELLWAKE_MANA_INPUT_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    }
}

fn payment_spell() -> Program {
    use spellwake_engine::{
        program::{ResolvingPlayer, ValueExpr},
        toolbox::{AdjustLifeSpec, PlayerSelector, PromptChoiceSpec},
    };
    let payer = ResolvingPlayer::Controller;
    let payment =
        Instruction::PromptChoice(Box::new(PromptChoiceSpec::offer_dynamic_mana_payment(
            payer,
            ManaCost::generic(2.into()),
            ValueExpr::Literal(0.into()),
            1,
            2,
        )));
    let gain = Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
        PlayerSelector::Resolving(payer),
        ValueExpr::Literal(1.into()),
    )));
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(BodyTarget::None, vec![payment, gain]),
    )
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn printed_and_ordinal_mana_limits_round_trip_and_reject_unqualified_spells() {
    use spellwake_engine::mana::ManaRestriction;
    for (limit, source_mark, target_mark, silver, acorn, prior, allowed) in [
        (
            ManaRestriction::NthSpellInTurn(2),
            None,
            None,
            false,
            false,
            false,
            false,
        ),
        (
            ManaRestriction::NthSpellInTurn(2),
            None,
            None,
            false,
            false,
            true,
            true,
        ),
        (
            ManaRestriction::UnCosts,
            None,
            None,
            false,
            false,
            false,
            false,
        ),
        (
            ManaRestriction::UnCosts,
            None,
            None,
            true,
            false,
            false,
            true,
        ),
        (
            ManaRestriction::UnCosts,
            None,
            None,
            false,
            true,
            false,
            true,
        ),
        (
            ManaRestriction::SpellWithWatermark,
            None,
            None,
            false,
            false,
            false,
            false,
        ),
        (
            ManaRestriction::SpellWithWatermark,
            None,
            Some("guild"),
            false,
            false,
            false,
            true,
        ),
        (
            ManaRestriction::SpellSharingWatermarkWithSource,
            None,
            Some("guild"),
            false,
            false,
            false,
            false,
        ),
        (
            ManaRestriction::SpellSharingWatermarkWithSource,
            Some("guild"),
            Some("other"),
            false,
            false,
            false,
            false,
        ),
        (
            ManaRestriction::SpellSharingWatermarkWithSource,
            Some("Guild"),
            Some("guild"),
            false,
            false,
            false,
            true,
        ),
    ] {
        let land = Program::land(
            BTreeSet::new(),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed([(ManaType::Blue, 1.into())].into())
                    .restricted(limit.clone()),
            }],
        );
        let spell = Program::artifact(Some(ManaCost::generic(1.into())), vec![]);
        let mut candidate = main_candidate(vec![
            card(1, A, ObjectDestination::Battlefield { controller: A }, land),
            card(2, A, ObjectDestination::Hand, spell),
            card(
                3,
                A,
                ObjectDestination::Hand,
                Program::artifact(Some(ManaCost::free()), vec![]),
            ),
        ]);
        let land_print = crate::automation_sync::printing_rules(&serde_json::json!({
            "border_color": "black", "watermark": source_mark,
        }));
        let spell_print = crate::automation_sync::printing_rules(&serde_json::json!({
            "border_color": if silver { "silver" } else { "black" },
            "security_stamp": if acorn { "acorn" } else { "oval" },
            "watermark": target_mark,
        }));
        candidate
            .seed_physical_printings(
                [
                    (CardId(1), land_print.physical("nonfoil")),
                    (CardId(2), spell_print.physical("nonfoil")),
                ]
                .into(),
            )
            .unwrap();
        let mut game = candidate.into_state();
        if prior {
            game = bridged(&game, viewer_a(), |view| PlayerAction::CastUntargeted {
                source: view
                    .issue(NativeReference::Object(object(&game, 3)))
                    .unwrap(),
                payment: None,
            });
            game = bridged(&game, viewer_a(), |_| PlayerAction::Pass {});
            game = bridged(&game, viewer_b(), |_| PlayerAction::Pass {});
        }
        let funded = bridged(&game, viewer_a(), |view| {
            let source = object(&game, 1);
            PlayerAction::ActivateMana {
                source: view.issue(NativeReference::Object(source)).unwrap(),
                ability: view
                    .issue(NativeReference::ManaAbility {
                        source,
                        ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                    })
                    .unwrap(),
            }
        });
        let mut view = scope(&funded, viewer_a());
        let snapshot = project_test(&mut view).unwrap();
        let me = snapshot
            .players
            .iter()
            .find(|p| p.seat_id == viewer_a())
            .unwrap();
        assert_eq!(me.restricted_mana.len(), 1);
        let lot = &me.restricted_mana[0];
        assert_eq!(
            lot.spell_number,
            matches!(limit, ManaRestriction::NthSpellInTurn(_)).then_some(2)
        );
        assert_eq!(
            lot.source_watermark,
            source_mark.map(str::to_ascii_lowercase)
        );
        let payment: PlayerPayment = serde_json::from_value(serde_json::json!({
            "spend":[{"color":"blue", "amount":"1"}], "restrictedMana":[lot]
        }))
        .unwrap();
        let source = view.handle_of_object(object(&funded, 2)).unwrap();
        assert_eq!(
            snapshot
                .cast_offers
                .iter()
                .flatten()
                .any(|offer| offer.source == source),
            allowed,
            "offer for {limit:?}"
        );
        let before = funded.clone();
        let result = view.propose(&command(
            &view,
            PlayerAction::CastUntargeted {
                source,
                payment: Some(payment),
            },
        ));
        assert_eq!(
            result.is_ok(),
            allowed,
            "{limit:?} source {source_mark:?} spell {target_mark:?}"
        );
        assert_eq!(funded, before);
        if let Ok(accepted) = result {
            super::super::input_codec::verify(&view, &accepted);
            assert_eq!(
                accepted
                    .candidate()
                    .state()
                    .execution()
                    .mana(A, ManaType::Blue),
                0.into()
            );
        }
    }
}

fn external_mana_grant() -> Program {
    use spellwake_content::{CatalogFace, InventoryCard};
    let name = "Borrowed mana";
    let card_text = InventoryCard {
        scryfall_id: Uuid::from_u128(13).to_string(),
        oracle_id: Some(Uuid::from_u128(14).to_string()),
        name: name.into(), layout: "normal".into(),
        faces: vec![CatalogFace {
            name: name.into(), type_line: Some("Sorcery".into()),
            oracle_text: Some("Until end of turn, you may tap lands you don't control for mana. Spend this mana only to cast spells.".into()),
            mana_cost: Some("{0}".into()), power: None, toughness: None, color_indicator: None,
        }],
        legalities: BTreeMap::new(), eligible_formats: vec![], required_by_base_formats: true,
        program_evidence: "external-mana-test",
    };
    spellwake_card_programs::v2_lowering::compile_v2_with_reason(&card_text, &vocabulary()).unwrap()
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn external_mana_intersects_source_and_grant_limits_without_merging_lots() {
    use spellwake_engine::mana::ManaRestriction;
    let converter = {
        let mut rock = Program::artifact(None, vec![]);
        rock.mana.push(ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::Fixed([(ManaType::Blue, 1.into())].into())
                .paid(ManaCost::generic(1.into())),
        });
        rock
    };
    let land = Program::land(
        BTreeSet::new(),
        vec![ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::Fixed([(ManaType::Green, 1.into())].into())
                .restricted(ManaRestriction::NotNonartifactSpell),
        }],
    );
    let initial = main_state(vec![
        card(1, A, ObjectDestination::Hand, external_mana_grant()),
        card(
            2,
            B,
            ObjectDestination::Battlefield { controller: B },
            land.clone(),
        ),
        card(
            3,
            A,
            ObjectDestination::Battlefield { controller: A },
            converter,
        ),
        card(
            4,
            A,
            ObjectDestination::Hand,
            Program::artifact(Some(ManaCost::generic(1.into())), vec![]),
        ),
        card(
            5,
            A,
            ObjectDestination::Hand,
            Program::creature(
                Some(ManaCost::generic(1.into())),
                1.into(),
                1.into(),
                BTreeSet::new(),
            ),
        ),
        card(6, A, ObjectDestination::Battlefield { controller: A }, land),
    ]);
    let stack = bridged(&initial, viewer_a(), |view| PlayerAction::CastUntargeted {
        source: view
            .issue(NativeReference::Object(object(&initial, 1)))
            .unwrap(),
        payment: None,
    });
    let passed = bridged(&stack, viewer_a(), |_| PlayerAction::Pass {});
    let active = bridged(&passed, viewer_b(), |_| PlayerAction::Pass {});
    let tap = |game: &GameState, id| {
        bridged(game, viewer_a(), |view| {
            let source = object(game, id);
            PlayerAction::ActivateMana {
                source: view.issue(NativeReference::Object(source)).unwrap(),
                ability: view
                    .issue(NativeReference::ManaAbility {
                        source,
                        ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                    })
                    .unwrap(),
            }
        })
    };
    let funded = tap(&tap(&active, 2), 6);
    let mut view = scope(&funded, viewer_a());
    let snapshot = project_test(&mut view).unwrap();
    let lots = &snapshot
        .players
        .iter()
        .find(|p| p.seat_id == viewer_a())
        .unwrap()
        .restricted_mana;
    assert_eq!(lots.len(), 2);
    let borrowed = lots
        .iter()
        .find(|lot| lot.additional_restriction.is_some())
        .unwrap();
    let own = lots
        .iter()
        .find(|lot| lot.additional_restriction.is_none())
        .unwrap();
    assert!(borrowed.restriction == own.restriction);
    let payment = |lot: &PlayerRestrictedManaSpend| -> PlayerPayment {
        serde_json::from_value(serde_json::json!({
            "spend":[{"color":"green","amount":"1"}], "restrictedMana":[lot]
        }))
        .unwrap()
    };
    let handle = |id| view.handle_of_object(object(&funded, id)).unwrap();
    let converter = snapshot
        .visible_objects
        .iter()
        .find(|o| o.handle == handle(3))
        .unwrap();
    let convert = |lot| {
        command(
            &view,
            PlayerAction::ActivateManaWithPayment {
                source: handle(3),
                ability: converter.abilities[0].handle.clone(),
                payment: payment(lot),
            },
        )
    };
    let cast = |id, lot| {
        command(
            &view,
            PlayerAction::CastUntargeted {
                source: handle(id),
                payment: Some(payment(lot)),
            },
        )
    };
    let before = funded.clone();
    assert!(
        view.propose(&convert(borrowed)).is_err(),
        "the grant forbids abilities"
    );
    assert!(
        view.propose(&cast(5, borrowed)).is_err(),
        "the source forbids nonartifact spells"
    );
    assert_eq!(funded, before);
    let converted = view
        .propose(&convert(own))
        .unwrap()
        .into_parts()
        .3
        .into_state();
    assert_eq!(converted.execution().mana(A, ManaType::Blue), 1.into());
    let allowed = view.propose(&cast(4, borrowed)).unwrap();
    super::super::input_codec::verify(&view, &allowed);
    let after = allowed.into_parts().3.into_state();
    assert_eq!(after.execution().mana(A, ManaType::Green), 1.into());
    let remaining = project_test(&mut scope(&after, viewer_a())).unwrap();
    assert!(
        remaining
            .players
            .iter()
            .find(|p| p.seat_id == viewer_a())
            .unwrap()
            .restricted_mana
            .as_slice()
            == std::slice::from_ref(own)
    );
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn external_mana_permission_is_probed_at_priority_and_payment_without_exposing_hidden_lands() {
    let grant = external_mana_grant();
    let mut rock = Program::artifact(None, vec![]);
    rock.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Green, 1.into())].into()),
    });
    let land = Program::land(BTreeSet::from([LandType::Forest]), vec![]);
    let field = ObjectDestination::Battlefield { controller: B };
    // This land produces mana without tapping. The permission must not
    // expose its counters to a different seat, even during a payment.
    use spellwake_engine::{effects::CounterKind, mana::CounterManaYield};
    let counter_land = Program::land(
        BTreeSet::new(),
        vec![ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::CounterBased(CounterManaYield::RemoveCounter {
                kind: CounterKind::Charge,
                mana_type: ManaType::Blue,
            }),
        }],
    );
    let mut initial = main_state(vec![
        card(1, A, ObjectDestination::Hand, grant),
        card(2, B, field, land.clone()),
        card(3, B, field, rock),
        card(4, B, ObjectDestination::Hand, land),
        card(5, A, ObjectDestination::Hand, payment_spell()),
        card(6, B, field, counter_land.clone()),
        card(
            7,
            A,
            ObjectDestination::Battlefield { controller: A },
            counter_land,
        ),
    ]);
    for id in [6, 7] {
        initial
            .seed_permanent_counter(object(&initial, id), CounterKind::Charge, 1.into())
            .unwrap();
    }
    let cast = |game: &GameState, id| {
        let stack = bridged(game, viewer_a(), |view| PlayerAction::CastUntargeted {
            source: view
                .issue(NativeReference::Object(object(game, id)))
                .unwrap(),
            payment: None,
        });
        let passed = bridged(&stack, viewer_a(), |_| PlayerAction::Pass {});
        bridged(&passed, viewer_b(), |_| PlayerAction::Pass {})
    };
    let active = cast(&initial, 1);
    let payment = cast(&active, 5);
    assert!(payment.pending_decision().is_some());
    for (game, allowed) in [(&initial, false), (&active, true), (&payment, true)] {
        let mut viewer = scope(game, viewer_a());
        let projected = viewer
            .project_with_facts(&metadata(), &Display::default())
            .unwrap();
        let snapshot = projected.snapshot();
        assert!(viewer.handle_of_object(object(game, 4)).is_none());
        for id in [2, 3, 6, 7] {
            let handle = viewer.handle_of_object(object(game, id)).unwrap();
            let obj = snapshot
                .visible_objects
                .iter()
                .find(|o| o.handle == handle)
                .unwrap();
            let mana = obj
                .abilities
                .iter()
                .find(|a| a.kind == PlayerAbilityKind::Mana)
                .unwrap();
            let legal = id == 7 || (id == 2 && allowed);
            assert_eq!(mana.can_activate, Some(legal));
            let tap = PlayerAction::ActivateMana {
                source: handle,
                ability: mana.handle.clone(),
            };
            assert_eq!(
                projected
                    .legal_surface()
                    .unwrap()
                    .basic_actions
                    .contains(&tap),
                legal
            );
            let result = viewer.propose(&command(&viewer, tap));
            if !legal {
                assert!(result.is_err());
                continue;
            }
            let paid = result.unwrap().into_parts().3.into_state();
            if id == 7 {
                assert_eq!(paid.execution().mana(A, ManaType::Blue), 1.into());
                for (land, remaining) in [(6, 1), (7, 0)] {
                    assert_eq!(
                        paid.execution()
                            .permanent_counter_count(object(&paid, land), CounterKind::Charge),
                        remaining.into()
                    );
                }
                continue;
            }
            assert_eq!(paid.execution().mana(A, ManaType::Green), 1.into());
            assert_eq!(
                paid.execution().unrestricted_mana(A, ManaType::Green),
                0.into()
            );
            assert_eq!(paid.execution().mana(B, ManaType::Green), 0.into());
            assert_eq!(
                paid.execution()
                    .window()
                    .cards()
                    .get(object(&paid, 2))
                    .unwrap()
                    .tapped(),
                Some(true)
            );
            let mut again = scope(&paid, viewer_a());
            let refreshed = project_test(&mut again).unwrap();
            let land = again.handle_of_object(object(&paid, 2)).unwrap();
            assert!(
                refreshed
                    .visible_objects
                    .iter()
                    .find(|o| o.handle == land)
                    .unwrap()
                    .abilities
                    .iter()
                    .all(|a| a.can_activate != Some(true))
            );
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn pending_payment_projects_the_same_sacrifice_then_resumes_the_prompt() {
    use crate::ai_runtime::{
        affordances::PriorityAffordances,
        compact::{
            AiActionPlan, compact_prompt_with_affordances, compact_reply_schema_for_snapshot,
        },
    };
    let spell = payment_spell();
    let mut altar = Program::artifact(None, vec![]);
    altar.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Colourless, 2.into())].into())
            .sacrifice(ManaSacrificeCost::ControlledCreature { tap: false }),
    });
    let battlefield = ObjectDestination::Battlefield { controller: A };
    let initial = main_state(vec![
        card(1, A, ObjectDestination::Hand, spell),
        card(2, A, battlefield, altar),
        card(
            3,
            A,
            battlefield,
            Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
        ),
    ]);
    let cast = bridged(&initial, viewer_a(), |view| PlayerAction::CastUntargeted {
        source: view
            .issue(NativeReference::Object(object(&initial, 1)))
            .unwrap(),
        payment: None,
    });
    let passed = bridged(&cast, viewer_a(), |_| PlayerAction::Pass {});
    let pending = bridged(&passed, viewer_b(), |_| PlayerAction::Pass {});
    let opponent = project_test(&mut scope(&pending, viewer_b())).unwrap();
    assert!(opponent.action_offers.is_empty());
    let mut viewer = scope(&pending, viewer_a());
    let projected = viewer
        .project_with_facts(&metadata(), &Display::default())
        .unwrap();
    let snapshot = projected.snapshot();
    assert!(matches!(
        snapshot.decisions[0].domain,
        PlayerDomain::Payment { .. }
    ));
    assert!(snapshot.cast_offers.is_none() && snapshot.land_play_offers.is_none());
    let [offer] = snapshot.action_offers.as_slice() else {
        panic!("one sacrifice")
    };
    let PlayerAction::ActivateManaWithCostObjects { objects, .. } = &offer.action else {
        panic!("expected explicit mana cost")
    };
    assert!(objects == &[viewer.handle_of_object(object(&pending, 3)).unwrap()]);
    let aff = PriorityAffordances::from_legal_surface(projected.legal_surface().unwrap());
    assert!(aff.special_actions.as_slice() == std::slice::from_ref(&offer.action));
    let (prompt, codec) = compact_prompt_with_affordances(snapshot, &aff, &[], None).unwrap();
    let state: serde_json::Value =
        serde_json::from_str(prompt.split_once("\nSTATE:\n").unwrap().1).unwrap();
    assert_eq!(
        state["payment_activations"][0]["action"]["kind"],
        "activate-mana-with-cost-objects"
    );
    let schema = compact_reply_schema_for_snapshot(snapshot).to_string();
    assert!(schema.contains("\"mana-offer\"") && schema.contains("\"choose\""));
    assert!(!schema.contains("\"pass\"") && !schema.contains("\"cast-batch\""));
    let activate = |index: usize, objects: Vec<&str>| {
        codec.expand_reply(
            &serde_json::json!({"action":{"kind":"mana-offer", "index": index, "objects":objects}})
                .to_string(),
            &snapshot.basis,
        )
    };
    assert!(activate(1, vec![]).is_err());
    assert!(activate(0, vec!["invalid"]).is_err());
    let AiActionPlan::Single(cmd) = activate(0, vec![]).unwrap().plan else {
        panic!("expected activation");
    };
    assert!(cmd.action == offer.action);
    let prepared = viewer.propose(&cmd).unwrap();
    super::super::input_codec::verify(&viewer, &prepared);
    let funded = prepared.into_parts().3.into_state();
    assert_eq!(funded.execution().mana(A, ManaType::Colourless), 2.into());
    let resolved = bridged(&funded, viewer_a(), |view| {
        let snapshot = project_test(view).unwrap();
        assert!(snapshot.action_offers.is_empty());
        PlayerAction::Choose {
            decision: snapshot.decisions[0].decision.clone(),
            response: PlayerChoice::Pay {
                payment: PlayerPayment {
                    from_lots: BTreeMap::new(),
                    graveyard_permission: None,
                    use_granted_flashback: false,
                    exile_cast_type: None,
                    alternative_cost_source: None,
                    spend: vec![ManaSpend {
                        color: ManaColor::Colourless,
                        amount: RulesCount::try_from("2".to_owned()).unwrap(),
                    }],
                    restricted_mana: Vec::new(),
                },
            },
        }
    });
    assert!(resolved.pending_decision().is_none());
    assert_eq!(resolved.execution().mana(A, ManaType::Colourless), 0.into());
    assert_eq!(resolved.execution().life_total(A), Some(&21.into()));
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn all_eligible_sacrifices_survive_the_probe_limit() {
    let mut altar = Program::artifact(None, vec![]);
    altar.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Colourless, 2.into())].into())
            .sacrifice(ManaSacrificeCost::ControlledCreature { tap: false }),
    });
    let game = main_state(
        (1..=130)
            .map(|id| {
                card(
                    id,
                    A,
                    ObjectDestination::Battlefield { controller: A },
                    if id == 1 {
                        altar.clone()
                    } else {
                        Program::creature(None, 1.into(), 1.into(), BTreeSet::new())
                    },
                )
            })
            .collect(),
    );
    let mut viewer = scope(&game, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    assert_eq!(snapshot.action_offers.len(), 1);
    let offer = &snapshot.action_offers[0];
    assert_eq!(offer.object_candidates.len(), 129);
    let mut choice = offer.action.clone();
    let PlayerAction::ActivateManaWithCostObjects { objects, .. } = &mut choice else {
        panic!("sacrifice")
    };
    *objects = vec![offer.object_candidates.last().unwrap().clone()];
    let accepted = viewer.propose(&command(&viewer, choice)).unwrap();
    super::super::input_codec::verify(&viewer, &accepted);
    let paid = accepted.into_parts().3.into_state();
    assert_eq!(paid.execution().mana(A, ManaType::Colourless), 2.into());
    assert_eq!(
        paid.execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Graveyard(A))
            .count(),
        1
    );
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn paid_mana_object_costs_spend_the_selected_permanent_and_the_quoted_input_together() {
    use spellwake_engine::mana::ManaRestriction;
    let field = ObjectDestination::Battlefield { controller: A };
    for sacrifice in [false, true] {
        for restricted in [false, true] {
            let mut producer = Program::artifact(None, vec![]);
            let green = ManaOutput::Fixed([(ManaType::Green, 1.into())].into());
            producer.mana.push(ManaAbility {
                id: ManaAbilityId(0),
                output: if restricted {
                    green.restricted(ManaRestriction::NotNonartifactSpell)
                } else {
                    ManaOutput::Fixed(
                        [(ManaType::Green, 1.into()), (ManaType::Red, 1.into())].into(),
                    )
                },
            });
            let mut converter = Program::artifact(None, vec![]);
            let blue = ManaOutput::Fixed([(ManaType::Blue, 2.into())].into());
            let output = if sacrifice {
                blue.sacrifice(ManaSacrificeCost::ControlledCreature { tap: false })
            } else {
                blue.tap_controlled_artifact()
            };
            converter.mana.push(ManaAbility {
                id: ManaAbilityId(0),
                output: output.paid(ManaCost::generic(1.into())),
            });
            let candidate = || {
                if sacrifice {
                    Program::creature(None, 1.into(), 1.into(), BTreeSet::new())
                } else {
                    Program::artifact(None, vec![])
                }
            };
            let initial = main_state(vec![
                card(1, A, field, producer),
                card(2, A, field, converter),
                card(3, A, field, candidate()),
                card(4, A, field, candidate()),
            ]);
            let funded = bridged(&initial, viewer_a(), |view| PlayerAction::ActivateMana {
                source: view
                    .issue(NativeReference::Object(object(&initial, 1)))
                    .unwrap(),
                ability: view
                    .issue(NativeReference::ManaAbility {
                        source: object(&initial, 1),
                        ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                    })
                    .unwrap(),
            });
            let before = funded.clone();
            let mut viewer = scope(&funded, viewer_a());
            let snapshot = project_test(&mut viewer).unwrap();
            let late = viewer.handle_of_object(object(&funded, 4)).unwrap();
            let offer = snapshot
                .action_offers
                .iter()
                .find(|offer| {
                    matches!(&offer.action, PlayerAction::ActivateManaWithCostObjects { objects,.. }
                    if objects.contains(&late) || offer.object_candidates.contains(&late))
                })
                .expect("both selected objects and paid mana must remain reachable");
            let mut action = offer.action.clone();
            let PlayerAction::ActivateManaWithCostObjects {
                objects, payment, ..
            } = &mut action
            else {
                unreachable!()
            };
            *objects = vec![late.clone()];
            let payment = payment.as_mut().unwrap();
            assert_eq!(payment.restricted_mana.len(), usize::from(restricted));
            assert_eq!(offer.mana_inputs.len(), if restricted { 0 } else { 2 });
            let green = crate::native_game::legal_surface::wire_mana_color(ManaType::Green);
            if !restricted {
                payment.spend[0].color = offer
                    .mana_inputs
                    .iter()
                    .find(|row| row.color != payment.spend[0].color)
                    .unwrap()
                    .color;
            }
            let spent_green = payment.spend[0].color == green;
            for invalid in [
                vec![],
                vec![late.clone(), late.clone()],
                vec![viewer.handle_of_object(object(&funded, 1)).unwrap()],
            ] {
                let mut rejected = action.clone();
                let PlayerAction::ActivateManaWithCostObjects { objects, .. } = &mut rejected
                else {
                    unreachable!()
                };
                *objects = invalid;
                assert!(viewer.propose(&command(&viewer, rejected)).is_err());
            }
            let mut free = action.clone();
            let PlayerAction::ActivateManaWithCostObjects { payment, .. } = &mut free else {
                unreachable!()
            };
            *payment = None;
            assert!(viewer.propose(&command(&viewer, free)).is_err());
            assert_eq!(funded, before);
            let prepared = viewer.propose(&command(&viewer, action)).unwrap();
            super::super::input_codec::verify(&viewer, &prepared);
            let paid = prepared.into_parts().3.into_state();
            assert_eq!(
                paid.execution().mana(A, ManaType::Green),
                i64::from(!spent_green).into()
            );
            assert_eq!(
                paid.execution().mana(A, ManaType::Red),
                i64::from(!restricted && spent_green).into()
            );
            assert_eq!(paid.execution().mana(A, ManaType::Blue), 2.into());
            assert!(paid.execution().restricted_mana().is_empty());
            let permanent = |id| {
                paid.execution()
                    .window()
                    .cards()
                    .get(object(&paid, id))
                    .unwrap()
            };
            assert_eq!(permanent(3).id(), object(&funded, 3));
            assert_eq!(permanent(3).tapped(), Some(false));
            if sacrifice {
                assert_eq!(permanent(4).zone(), ObjectZone::Graveyard(A));
            } else {
                assert_eq!(permanent(4).id(), object(&funded, 4));
                assert_eq!(permanent(4).tapped(), Some(true));
            }
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn mana_sacrifice_filters_before_the_combination_budget_and_charges_only_on_confirmation() {
    let victim = 129;
    let mut altar = Program::artifact(None, vec![]);
    altar.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Colourless, 2.into())].into())
            .sacrifice(ManaSacrificeCost::ControlledCreature { tap: false }),
    });
    let cards = (1..=130)
        .map(|id| {
            let controller = if id == 130 { B } else { A };
            let program = if id == victim || id == 130 {
                Program::creature(None, 1.into(), 1.into(), BTreeSet::new())
            } else if id == 2 {
                altar.clone()
            } else {
                Program::land(BTreeSet::new(), vec![])
            };
            card(
                id,
                controller,
                ObjectDestination::Battlefield { controller },
                program,
            )
        })
        .collect();
    let game = main_state(cards);
    let before = game.clone();
    let mut viewer = scope(&game, viewer_a());
    let mut snapshot = project_test(&mut viewer).unwrap();
    let creature = viewer.handle_of_object(object(&game, victim)).unwrap();
    let command_for = |handle| PlayerAction::ActivateManaWithCostObjects {
        payment: None,
        bundle: None,
        source: viewer.handle_of_object(object(&game, 2)).unwrap(),
        ability: snapshot
            .visible_objects
            .iter()
            .flat_map(|o| &o.abilities)
            .find(|a| a.kind == PlayerAbilityKind::Mana)
            .unwrap()
            .handle
            .clone(),
        objects: vec![handle],
    };
    let action = command_for(creature.clone());
    let prepared = viewer.propose(&command(&viewer, action.clone())).unwrap();
    for invalid in [3, 130] {
        let handle = viewer.handle_of_object(object(&game, invalid)).unwrap();
        assert!(
            viewer
                .propose(&command(&viewer, command_for(handle)))
                .is_err()
        );
    }
    let check = |offers: &[PlayerActionOffer]| {
        assert!(offers.len() == 1 && offers[0].action == action && offers[0].taps.is_empty());
    };
    check(&snapshot.action_offers);
    // Exercise both candidate orders explicitly, independent of opaque handles.
    snapshot
        .visible_objects
        .sort_by_key(|o| o.handle == creature);
    check(
        &crate::native_game::legal_surface::probe_legal_surface(&viewer, &snapshot)
            .unwrap()
            .action_offers,
    );
    snapshot.visible_objects.reverse();
    check(
        &crate::native_game::legal_surface::probe_legal_surface(&viewer, &snapshot)
            .unwrap()
            .action_offers,
    );
    assert_eq!(game, before);
    super::super::input_codec::verify(&viewer, &prepared);
    let paid = prepared.into_parts().3.into_state();
    assert_eq!(paid.execution().mana(A, ManaType::Colourless), 2.into());
    let zone = |id| {
        paid.execution()
            .window()
            .cards()
            .get(object(&paid, id))
            .unwrap()
            .zone()
    };
    assert_eq!(zone(victim), ObjectZone::Graveyard(A));
    assert_eq!(zone(130), ObjectZone::Battlefield);
    assert_eq!(zone(2), ObjectZone::Battlefield);
}

fn verify_paid_output(
    viewer: &NativeScope<'_>,
    snapshot: &crate::player_wire::PlayerSnapshot,
    funded: &GameState,
    restricted: bool,
) {
    use crate::{
        api::mana_quote_test,
        player_wire::{ManaColor, ManaSpend, PlayerActionOffer, PlayerPayment},
    };
    use serde_json::json;
    let offer = &snapshot.action_offers[0];
    let PlayerAction::ActivateHybridMana {
        source,
        ability,
        payment: sample,
        ..
    } = &offer.action
    else {
        panic!()
    };
    assert_eq!(offer.mana_inputs.len(), 2);
    let mut cases = vec![];
    for (color, amount) in [(ManaColor::Red, "3"), (ManaColor::Green, "2")] {
        let row = offer.mana_inputs.iter().find(|r| r.color == color).unwrap();
        assert_eq!(row.restricted.len(), usize::from(restricted));
        let request = command(
            viewer,
            PlayerAction::ActivateManaWithPayment {
                source: source.clone(),
                ability: ability.clone(),
                payment: PlayerPayment {
                    spend: vec![ManaSpend {
                        color,
                        amount: sample.spend[0].amount.clone(),
                    }],
                    restricted_mana: row.restricted.clone(),
                    ..sample.clone()
                },
            },
        );
        let body = json!({"viewerSeatId":viewer_a(), "command":request});
        let response = mana_quote_test(viewer, snapshot, body.clone()).unwrap();
        let repriced: PlayerActionOffer =
            serde_json::from_value(response["offer"].clone()).unwrap();
        let range = repriced.mana_bundle.unwrap();
        assert_eq!(String::from(range.minimum.clone()), amount);
        assert_eq!(range.minimum, range.maximum);
        assert!(!repriced.quote_mana_output);
        let mut malformed = body.clone();
        malformed["command"]["action"]["payment"]["spend"][0]["amount"] = json!("2");
        assert!(mana_quote_test(viewer, snapshot, malformed).is_none());
        assert!(
            mana_quote_test(
                viewer,
                snapshot,
                json!({"viewerSeatId":viewer_b(), "command":request})
            )
            .is_none()
        );
        let mut stale = request.clone();
        stale.basis.context_id = uuid::Uuid::new_v4();
        assert!(
            mana_quote_test(
                viewer,
                snapshot,
                json!({"viewerSeatId":viewer_a(), "command":stale})
            )
            .is_none()
        );
        let mut wrong = repriced.action.clone();
        let PlayerAction::ActivateHybridMana { bundle, .. } = &mut wrong else {
            panic!()
        };
        bundle.spend[0].amount =
            crate::player_wire::RulesCount::try_from(String::from(if amount == "3" {
                "2"
            } else {
                "3"
            }))
            .unwrap();
        assert!(viewer.propose(&command(viewer, wrong)).is_err());
        let prepared = viewer.propose(&command(viewer, repriced.action)).unwrap();
        super::super::input_codec::verify(viewer, &prepared);
        let paid = prepared.into_parts().3.into_state();
        assert_eq!(
            paid.execution().mana(A, ManaType::Green),
            i64::from(color == ManaColor::Red).into()
        );
        assert_eq!(
            paid.execution().mana(A, ManaType::Red),
            i64::from(color == ManaColor::Green).into()
        );
        assert_eq!(
            String::from(paid.execution().mana(A, ManaType::White)),
            amount
        );
        assert_eq!(funded.execution().mana(A, ManaType::Green), 1.into());
        assert_eq!(funded.execution().mana(A, ManaType::Red), 1.into());
        cases.push(json!({"body":body,"response":response}));
    }
    if restricted && let Some(path) = std::env::var_os("SPELLWAKE_MANA_QUOTE_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&json!({"snapshot":snapshot, "cases":cases})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn same_color_restricted_lot_preserves_unrestricted_mana_for_subsequent_cast() {
    use spellwake_engine::mana::ManaRestriction;
    let field = ObjectDestination::Battlefield { controller: A };
    let mut free_producer = Program::artifact(None, vec![]);
    free_producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Blue, 1.into()), (ManaType::Red, 1.into())].into()),
    });
    let mut restricted_producer = Program::artifact(None, vec![]);
    restricted_producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Blue, 1.into())].into())
            .restricted(ManaRestriction::ArtifactSpellOrAbility),
    });
    let mut converter = Program::artifact(None, vec![]);
    converter.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Colourless, 1.into())].into())
            .paid(ManaCost::generic(1.into())),
    });
    let non_artifact_spell = Program::creature(
        Some(ManaCost::one(ManaType::Blue)),
        2.into(),
        2.into(),
        BTreeSet::new(),
    );
    let initial = main_state(vec![
        card(1, A, field, free_producer),
        card(2, A, field, restricted_producer),
        card(3, A, field, converter),
        card(4, A, ObjectDestination::Hand, non_artifact_spell),
    ]);
    let s1 = bridged(&initial, viewer_a(), |view| PlayerAction::ActivateMana {
        source: view
            .issue(NativeReference::Object(object(&initial, 1)))
            .unwrap(),
        ability: view
            .issue(NativeReference::ManaAbility {
                source: object(&initial, 1),
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            })
            .unwrap(),
    });
    let funded = bridged(&s1, viewer_a(), |view| PlayerAction::ActivateMana {
        source: view.issue(NativeReference::Object(object(&s1, 2))).unwrap(),
        ability: view
            .issue(NativeReference::ManaAbility {
                source: object(&s1, 2),
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            })
            .unwrap(),
    });
    let mut viewer = scope(&funded, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let offer = snapshot
        .action_offers
        .iter()
        .find(|o| matches!(&o.action, PlayerAction::ActivateManaWithPayment { .. }))
        .expect("artifact converter offer");
    let blue_band = offer
        .mana_inputs
        .iter()
        .find(|b| b.color == ManaColor::Blue)
        .expect("blue band with restricted lot");
    assert_eq!(String::from(blue_band.unrestricted.clone()), "1");
    assert_eq!(blue_band.restricted.len(), 1);
    assert_eq!(String::from(blue_band.maximum.clone()), "1");

    // Spend the artifact-only Blue lot -> preserves unrestricted Blue to cast the non-artifact instant!
    let PlayerAction::ActivateManaWithPayment {
        source, ability, ..
    } = &offer.action
    else {
        unreachable!()
    };
    let spend_restricted = PlayerAction::ActivateManaWithPayment {
        source: source.clone(),
        ability: ability.clone(),
        payment: PlayerPayment {
            from_lots: Default::default(),
            graveyard_permission: None,
            use_granted_flashback: false,
            exile_cast_type: None,
            alternative_cost_source: None,
            spend: vec![ManaSpend {
                color: ManaColor::Blue,
                amount: crate::player_wire::RulesCount::try_from("1".to_owned()).unwrap(),
            }],
            restricted_mana: blue_band.restricted.clone(),
        },
    };
    let after_restricted = viewer
        .propose(&command(&viewer, spend_restricted))
        .unwrap()
        .into_parts()
        .3
        .into_state();
    assert_eq!(
        after_restricted
            .execution()
            .unrestricted_mana(A, ManaType::Blue),
        1.into()
    );
    assert!(after_restricted.execution().restricted_mana().is_empty());
    let mut after_scope = scope(&after_restricted, viewer_a());
    let after_snap = project_test(&mut after_scope).unwrap();
    assert!(
        after_snap
            .cast_offers
            .as_ref()
            .is_some_and(|offers| !offers.is_empty()),
        "unrestricted Blue remains available to cast non-artifact instant"
    );

    // Contrast: spending free Blue leaves only artifact-only Blue, so the non-artifact instant cannot be cast.
    let spend_free = PlayerAction::ActivateManaWithPayment {
        source: source.clone(),
        ability: ability.clone(),
        payment: PlayerPayment {
            from_lots: Default::default(),
            graveyard_permission: None,
            use_granted_flashback: false,
            exile_cast_type: None,
            alternative_cost_source: None,
            spend: vec![ManaSpend {
                color: ManaColor::Blue,
                amount: crate::player_wire::RulesCount::try_from("1".to_owned()).unwrap(),
            }],
            restricted_mana: vec![],
        },
    };
    let after_free = viewer
        .propose(&command(&viewer, spend_free))
        .unwrap()
        .into_parts()
        .3
        .into_state();
    assert_eq!(
        after_free.execution().unrestricted_mana(A, ManaType::Blue),
        0.into()
    );
    assert_eq!(after_free.execution().restricted_mana().len(), 1);
    let mut free_scope = scope(&after_free, viewer_a());
    let free_snap = project_test(&mut free_scope).unwrap();
    assert!(
        free_snap.cast_offers.as_ref().is_none_or(Vec::is_empty),
        "artifact-only Blue cannot cast non-artifact instant"
    );
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn combined_cost_object_and_dynamic_mana_bundle_quotes_post_cost_power() {
    use crate::api::mana_quote_test;
    use serde_json::json;
    use spellwake_engine::characteristics::{
        ControllerSelector, NumericExpression, NumericPair, PermanentSelector, StaticAbilityId,
        StaticContinuousAbility, StaticPart, StaticParts, StaticPlayerStat,
    };
    use spellwake_engine::mana::{DynamicManaYield, ManaOutputModifier};

    let field = ObjectDestination::Battlefield { controller: A };
    let mut creature = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    let green = NumericExpression::PlayerStat(StaticPlayerStat::ManaInPool(ManaType::Green));
    creature.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(0),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
            power: green.clone(),
            toughness: green,
        })]),
    }));
    let mut producer = Program::artifact(None, vec![]);
    producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Green, 1.into()), (ManaType::Red, 1.into())].into()),
    });
    let mut converter = Program::artifact(None, vec![]);
    converter.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::TapControlledPermanents {
                filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                count: 1,
                tap_source: false,
            },
            output: Box::new(
                ManaOutput::Dynamic(DynamicManaYield::GreatestCreaturePower)
                    .paid(ManaCost::generic(1.into())),
            ),
        },
    });
    let relic = Program::artifact(None, vec![]);
    let initial = main_state(vec![
        card(1, A, field, producer),
        card(2, A, field, converter),
        card(3, A, field, creature),
        card(4, A, field, relic.clone()),
        card(5, A, field, relic),
    ]);
    let funded = bridged(&initial, viewer_a(), |view| PlayerAction::ActivateMana {
        source: view
            .issue(NativeReference::Object(object(&initial, 1)))
            .unwrap(),
        ability: view
            .issue(NativeReference::ManaAbility {
                source: object(&initial, 1),
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            })
            .unwrap(),
    });
    let mut viewer = scope(&funded, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let offer = snapshot
        .action_offers
        .iter()
        .find(|o| matches!(&o.action, PlayerAction::ActivateManaWithCostObjects { .. }))
        .expect("combined cost-object + dynamic output offer");
    assert!(offer.quote_mana_output);
    assert!(offer.mana_bundle.is_some());
    assert_eq!(offer.mana_inputs.len(), 2);

    let PlayerAction::ActivateManaWithCostObjects {
        source, ability, ..
    } = &offer.action
    else {
        unreachable!()
    };
    let relic_handle = viewer
        .issue(NativeReference::Object(object(&funded, 5)))
        .unwrap();
    for (color, expected) in [(ManaColor::Red, "3"), (ManaColor::Green, "2")] {
        let req = command(
            &viewer,
            PlayerAction::ActivateManaWithCostObjects {
                source: source.clone(),
                ability: ability.clone(),
                objects: vec![relic_handle.clone()],
                payment: Some(PlayerPayment {
                    from_lots: Default::default(),
                    graveyard_permission: None,
                    use_granted_flashback: false,
                    exile_cast_type: None,
                    alternative_cost_source: None,
                    spend: vec![ManaSpend {
                        color,
                        amount: crate::player_wire::RulesCount::try_from("1".to_owned()).unwrap(),
                    }],
                    restricted_mana: vec![],
                }),
                bundle: None,
            },
        );
        let resp = mana_quote_test(
            &viewer,
            &snapshot,
            json!({"viewerSeatId": viewer_a(), "command": req}),
        )
        .expect("post-cost dynamic quote");
        let quoted: PlayerActionOffer = serde_json::from_value(resp["offer"].clone()).unwrap();
        let range = quoted.mana_bundle.as_ref().unwrap();
        assert_eq!(String::from(range.minimum.clone()), expected);
        assert_eq!(range.minimum, range.maximum);
        let paid = viewer
            .propose(&command(&viewer, quoted.action))
            .unwrap()
            .into_parts()
            .3
            .into_state();
        assert_eq!(
            String::from(paid.execution().mana(A, ManaType::White)),
            expected
        );
        assert!(
            paid.execution()
                .window()
                .cards()
                .get(object(&paid, 5))
                .unwrap()
                .tapped()
                .unwrap()
        );
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn dynamic_mana_output_transitions_between_zero_and_positive_without_phantom_credit() {
    use crate::api::mana_quote_test;
    use serde_json::json;
    use spellwake_engine::characteristics::{
        ControllerSelector, NumericExpression, NumericPair, PermanentSelector, StaticAbilityId,
        StaticContinuousAbility, StaticPart, StaticParts, StaticPlayerStat,
    };
    use spellwake_engine::mana::DynamicManaYield;

    let field = ObjectDestination::Battlefield { controller: A };
    // Base 0/2 creature gets +1/+1 for each green mana in pool -> 1 power with G, 0 after spending G.
    let mut creature = Program::creature(None, 0.into(), 2.into(), BTreeSet::new());
    let green = NumericExpression::PlayerStat(StaticPlayerStat::ManaInPool(ManaType::Green));
    creature.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(0),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
            power: green.clone(),
            toughness: green,
        })]),
    }));
    let mut producer = Program::artifact(None, vec![]);
    producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Green, 1.into()), (ManaType::Red, 1.into())].into()),
    });
    let mut converter = Program::artifact(None, vec![]);
    converter.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Dynamic(DynamicManaYield::GreatestCreaturePower)
            .paid(ManaCost::generic(1.into())),
    });
    let initial = main_state(vec![
        card(1, A, field, producer),
        card(2, A, field, converter),
        card(3, A, field, creature),
    ]);
    let funded = bridged(&initial, viewer_a(), |view| PlayerAction::ActivateMana {
        source: view
            .issue(NativeReference::Object(object(&initial, 1)))
            .unwrap(),
        ability: view
            .issue(NativeReference::ManaAbility {
                source: object(&initial, 1),
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            })
            .unwrap(),
    });
    let mut viewer = scope(&funded, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let [offer] = snapshot.action_offers.as_slice() else {
        panic!("expected dynamic converter offer")
    };
    assert!(offer.quote_mana_output);
    let (source, ability) = match &offer.action {
        PlayerAction::ActivateManaWithPayment {
            source, ability, ..
        }
        | PlayerAction::ActivateHybridMana {
            source, ability, ..
        } => (source.clone(), ability.clone()),
        _ => panic!("expected paid converter action"),
    };

    // Spending Green drops power to 0 -> zero output (no mana_bundle, no phantom credit!).
    let spend_g = command(
        &viewer,
        PlayerAction::ActivateManaWithPayment {
            source: source.clone(),
            ability: ability.clone(),
            payment: PlayerPayment {
                from_lots: Default::default(),
                graveyard_permission: None,
                use_granted_flashback: false,
                exile_cast_type: None,
                alternative_cost_source: None,
                spend: vec![ManaSpend {
                    color: ManaColor::Green,
                    amount: crate::player_wire::RulesCount::try_from("1".to_owned()).unwrap(),
                }],
                restricted_mana: vec![],
            },
        },
    );
    let zero_resp = mana_quote_test(
        &viewer,
        &snapshot,
        json!({"viewerSeatId": viewer_a(), "command": spend_g}),
    )
    .expect("zero output quote");
    let zero_offer: PlayerActionOffer = serde_json::from_value(zero_resp["offer"].clone()).unwrap();
    assert!(zero_offer.mana_bundle.is_none());
    assert!(matches!(
        zero_offer.action,
        PlayerAction::ActivateManaWithPayment { .. }
    ));
    let zero_state = viewer
        .propose(&command(&viewer, zero_offer.action))
        .unwrap()
        .into_parts()
        .3
        .into_state();
    assert_eq!(zero_state.execution().mana(A, ManaType::Green), 0.into());
    assert_eq!(zero_state.execution().mana(A, ManaType::Red), 1.into());
    assert_eq!(zero_state.execution().mana(A, ManaType::White), 0.into());
    assert_eq!(
        zero_state.execution().mana(A, ManaType::Colourless),
        0.into()
    );

    // Spending Red keeps power at 1 -> positive 1-mana bundle!
    let spend_r = command(
        &viewer,
        PlayerAction::ActivateManaWithPayment {
            source,
            ability,
            payment: PlayerPayment {
                from_lots: Default::default(),
                graveyard_permission: None,
                use_granted_flashback: false,
                exile_cast_type: None,
                alternative_cost_source: None,
                spend: vec![ManaSpend {
                    color: ManaColor::Red,
                    amount: crate::player_wire::RulesCount::try_from("1".to_owned()).unwrap(),
                }],
                restricted_mana: vec![],
            },
        },
    );
    let pos_resp = mana_quote_test(
        &viewer,
        &snapshot,
        json!({"viewerSeatId": viewer_a(), "command": spend_r}),
    )
    .expect("positive output quote");
    let pos_offer: PlayerActionOffer = serde_json::from_value(pos_resp["offer"].clone()).unwrap();
    assert_eq!(String::from(pos_offer.mana_bundle.unwrap().maximum), "1");
    let pos_state = viewer
        .propose(&command(&viewer, pos_offer.action))
        .unwrap()
        .into_parts()
        .3
        .into_state();
    assert_eq!(pos_state.execution().mana(A, ManaType::Green), 1.into());
    assert_eq!(pos_state.execution().mana(A, ManaType::Red), 0.into());
    assert_eq!(pos_state.execution().mana(A, ManaType::White), 1.into());
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn spell_restricted_mana_combines_late_compatible_lots_beyond_six_lot_limit() {
    use spellwake_engine::mana::ManaRestriction;
    let field = ObjectDestination::Battlefield { controller: A };
    let rules = [
        ManaRestriction::PlaneswalkerSpell,
        ManaRestriction::CreatureSpell,
        ManaRestriction::InstantOrSorcerySpell,
        ManaRestriction::EnchantmentSpell,
        ManaRestriction::LegendarySpell,
        ManaRestriction::MulticoloredSpell,
        ManaRestriction::ArtifactSpell,
        ManaRestriction::ArtifactSpellOrAbility,
    ];
    let mut cards = Vec::new();
    for (i, rule) in rules.into_iter().enumerate() {
        let mut p = Program::artifact(None, vec![]);
        p.mana.push(ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::Fixed([(ManaType::Colourless, 1.into())].into()).restricted(rule),
        });
        cards.push(card((i + 1) as u64, A, field, p));
    }
    let artifact_spell = Program::artifact(Some(ManaCost::generic(2.into())), vec![]);
    cards.push(card(20, A, ObjectDestination::Hand, artifact_spell));

    let mut state = main_state(cards);
    for id in 1..=8 {
        state = bridged(&state, viewer_a(), |view| PlayerAction::ActivateMana {
            source: view
                .issue(NativeReference::Object(object(&state, id)))
                .unwrap(),
            ability: view
                .issue(NativeReference::ManaAbility {
                    source: object(&state, id),
                    ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                })
                .unwrap(),
        });
    }
    assert_eq!(state.execution().restricted_mana().len(), 8);
    let mut viewer = scope(&state, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let offer = snapshot
        .cast_offers
        .as_ref()
        .and_then(|offers| offers.first())
        .expect("artifact spell must remain castable with 6 incompatible + 2 compatible lots");
    let cast_action = PlayerAction::CastUntargeted {
        source: offer.source.clone(),
        payment: offer.payment.clone(),
    };
    let cast_state = viewer
        .propose(&command(&viewer, cast_action))
        .unwrap()
        .into_parts()
        .3
        .into_state();
    assert_eq!(
        cast_state.execution().mana(A, ManaType::Colourless),
        6.into()
    );
    assert_eq!(cast_state.execution().restricted_mana().len(), 6);
}
