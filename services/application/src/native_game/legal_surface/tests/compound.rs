//! End-to-end announcement regressions with deterministic floating mana.
use super::*;
mod activation_choices;
mod grant_choices;
mod ordered_pairs;
mod price_pages;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_engine::{
    game::{GameCommand, GameInput},
    mana::FloatingMana,
    object_identity::ObjectZone,
};

fn vocab() -> Arc<CreatureTypeVocabulary> {
    Arc::new(
        CreatureTypeVocabulary::new(
            "test-rules".into(),
            [7; 32],
            [
                "Artificer",
                "Bear",
                "Beast",
                "Cleric",
                "Dryad",
                "Elemental",
                "Elf",
                "Flagbearer",
                "Goblin",
                "Human",
                "Thopter",
                "Wizard",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        )
        .unwrap(),
    )
}

fn face(name: &str, ty: &str, cost: &str, text: &str, stats: Option<(&str, &str)>) -> CatalogFace {
    CatalogFace {
        name: name.into(),
        type_line: Some(ty.into()),
        oracle_text: Some(text.into()),
        mana_cost: Some(cost.into()),
        power: stats.map(|(p, _)| p.into()),
        toughness: stats.map(|(_, t)| t.into()),
        color_indicator: None,
    }
}

fn compile(faces: Vec<CatalogFace>) -> Program {
    let name = faces
        .iter()
        .map(|f| f.name.as_str())
        .collect::<Vec<_>>()
        .join(" // ");
    spellwake_card_programs::v2_lowering::compile_v2_with_reason(
        &InventoryCard {
            scryfall_id: Uuid::from_u128(1).to_string(),
            oracle_id: Some(Uuid::from_u128(2).to_string()),
            name,
            layout: if faces.len() == 1 {
                "normal"
            } else if faces[1]
                .type_line
                .as_deref()
                .is_some_and(|s| s.contains("Adventure"))
            {
                "adventure"
            } else {
                "split"
            }
            .into(),
            faces,
            legalities: BTreeMap::new(),
            eligible_formats: vec![],
            required_by_base_formats: false,
            program_evidence: "compound announcement fixture",
        },
        &vocab(),
    )
    .expect("compile announcement")
}

fn fixture(
    cards: Vec<SeedCard>,
    mana: &[(ManaType, i64)],
    active: SeatId,
) -> (GameState, TestDisplay) {
    let order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![SEAT_A, SEAT_B],
        active,
        cards,
        order,
        mana.iter()
            .map(|&(mana_type, n)| FloatingMana {
                player: SEAT_A,
                mana_type,
                amount: n.into(),
            })
            .collect(),
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab(),
        Arc::new(NameRules::literal_names()),
    );
    let ctx = test_context(&vocab());
    let game = GameState::initialize_scheduled(
        GameId(77),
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
    (game, display)
}

fn resolve(state: &GameState) -> GameState {
    let mut game = state.clone();
    for _ in 0..2 {
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: game.execution().window().unpassed_priority_holders()[0],
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    game
}

fn cast(source: &PlayerHandle, price: &crate::player_wire::PlayerCastCostOption) -> PlayerAction {
    PlayerAction::CastWithResources {
        source: source.clone(),
        target: None,
        face: price.face,
        adventure: price.adventure,
        payment: price.payment.clone(),
        additional: price.additional.clone(),
        intent: price.intent.clone(),
        chosen_x: price
            .x
            .map(|x| RulesCount::try_from(x.to_string()).unwrap()),
        resources: vec![],
        hybrid_choices: vec![],
        fixed_targets: vec![],
        permanent_targets: vec![],
        slot_targets: vec![],
        target_division: vec![],
        modes: vec![],
        use_alternative: false,
        gift_recipient_seat_id: price.gift_recipient_seat_id,
        sticker_kicker: false,
    }
}

#[test]
fn gift_and_kicker_bind_the_offered_target_count_to_the_price() {
    let target = compile(vec![face(
        "Test Automaton",
        "Artifact Creature — Elf",
        "{1}",
        "",
        Some(("1", "1")),
    )]);
    for (name, kind, cost, text, zone, mana) in [
        (
            "Wear Down",
            "Sorcery",
            "{1}{G}",
            "Gift a card\nDestroy target artifact or enchantment. If the gift was promised, instead destroy two target artifacts and/or enchantments.",
            ObjectDestination::Battlefield { controller: SEAT_A },
            ManaType::Green,
        ),
        (
            "Peerless Recycling",
            "Instant",
            "{1}{G}",
            "Gift a card\nReturn target permanent card from your graveyard to your hand. If the gift was promised, instead return two target permanent cards from your graveyard to your hand.",
            ObjectDestination::Graveyard,
            ManaType::Green,
        ),
        (
            "Blood Beckoning",
            "Sorcery",
            "{B}",
            "Kicker {3}\nReturn target creature card from your graveyard to your hand. If this spell was kicked, instead return two target creature cards from your graveyard to your hand.",
            ObjectDestination::Graveyard,
            ManaType::Black,
        ),
    ] {
        let spell = compile(vec![face(name, kind, cost, text, None)]);
        let gift = spell.gift.is_some();
        let (game, display) = fixture(
            vec![
                seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
                seed_card(2, SEAT_A, zone, target.clone()),
                seed_card(3, SEAT_A, zone, target.clone()),
            ],
            &[(mana, 4)],
            SEAT_A,
        );
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
        let options = offer.cost_options.as_ref().expect("both prices");
        assert_eq!(options.len(), 2, "{name}");
        for paid in [false, true] {
            let price = options.iter().find(|p| (p.id != "normal") == paid).unwrap();
            assert_eq!(price.gift_recipient_seat_id, (paid && gift).then(viewer_b));
            assert_eq!(price.additional.len(), usize::from(paid && !gift));
            let slots = price.slots.as_ref().unwrap();
            let count = 1 + usize::from(paid);
            assert_eq!(slots.len(), count, "{name}");
            assert!(
                slots
                    .iter()
                    .all(|s| s.group == Some(0) && s.targets.len() == 2)
            );
            for n in 0..=2 {
                let mut action = cast(&offer.source, price);
                let PlayerAction::CastWithResources {
                    permanent_targets, ..
                } = &mut action
                else {
                    unreachable!()
                };
                *permanent_targets = slots[0].targets.iter().rev().take(n).cloned().collect();
                assert_eq!(
                    propose_single(&scope, &action).is_ok(),
                    n == count,
                    "{name} paid={paid} targets={n}"
                );
            }
        }
    }
}

#[test]
fn gift_and_kicker_preserve_zero_and_optional_targets_per_price() {
    let target = compile(vec![face(
        "Test Elf",
        "Creature — Elf",
        "{1}",
        "",
        Some(("1", "1")),
    )]);
    for (name, kind, cost, text, zone, normal) in [
        (
            "Dewdrop Cure",
            "Sorcery",
            "{2}{W}",
            "Gift a card\nReturn up to two target creature cards each with mana value 2 or less from your graveyard to the battlefield. If the gift was promised, instead return up to three target creature cards each with mana value 2 or less from your graveyard to the battlefield.",
            ObjectDestination::Graveyard,
            (0, 2),
        ),
        (
            "Divine Resilience",
            "Instant",
            "{W}",
            "Kicker {2}{W}\nTarget creature you control gains indestructible until end of turn. If this spell was kicked, instead any number of target creatures you control gain indestructible until end of turn.",
            ObjectDestination::Battlefield { controller: SEAT_A },
            (1, 1),
        ),
    ] {
        let spell = compile(vec![face(name, kind, cost, text, None)]);
        let gift = spell.gift.is_some();
        let (game, display) = fixture(
            vec![
                seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
                seed_card(2, SEAT_A, zone, target.clone()),
                seed_card(3, SEAT_A, zone, target.clone()),
                seed_card(4, SEAT_A, zone, target.clone()),
                seed_card(5, SEAT_B, ObjectDestination::LibraryTop, target.clone()),
            ],
            &[(ManaType::White, 4)],
            SEAT_A,
        );
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
        let options = offer.cost_options.as_ref().expect("both prices");
        assert_eq!(options.len(), 2, "{name}");
        for paid in [false, true] {
            let price = options.iter().find(|p| (p.id != "normal") == paid).unwrap();
            assert_eq!(price.gift_recipient_seat_id, (paid && gift).then(viewer_b));
            assert_eq!(price.additional.len(), usize::from(paid && !gift));
            let slots = price.slots.as_ref().unwrap();
            let (min, max) = if paid { (0, 3) } else { normal };
            assert_eq!(slots.len(), max, "{name} paid={paid}");
            assert_eq!(slots[0].minimum.map(usize::from).unwrap_or(max), min);
            assert!(
                slots
                    .iter()
                    .all(|s| s.group == Some(0) && s.targets.len() == 3)
            );
            for mask in 0..8 {
                let mut action = cast(&offer.source, price);
                let PlayerAction::CastWithResources {
                    permanent_targets, ..
                } = &mut action
                else {
                    unreachable!()
                };
                *permanent_targets = slots[0]
                    .targets
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, t)| t.clone())
                    .collect();
                let n = permanent_targets.len();
                assert_eq!(
                    propose_single(&scope, &action).is_ok(),
                    (min..=max).contains(&n),
                    "{name} paid={paid} mask={mask}"
                );
            }
        }
    }
}

/// Simultaneous sacrifices of nontokens give the owner a graveyard-order
/// decision before the cost is committed. Submit through the projected handles.
fn order_sacrifices(pending: &GameState, display: &TestDisplay) -> GameState {
    use crate::player_wire::{DecisionKind, PlayerChoice, PlayerDomain};
    let mut scope = scope_for(pending, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(pending), display)
        .unwrap();
    let [decision] = view.snapshot().decisions.as_slice() else {
        panic!("one pending order")
    };
    assert!(decision.kind == DecisionKind::LinkedReturnOrder);
    let PlayerDomain::Ordering { objects, .. } = &decision.domain else {
        panic!("order sacrifices")
    };
    assert_eq!(objects.len(), 2);
    let reply = |ordered| PlayerAction::Choose {
        decision: decision.decision.clone(),
        response: PlayerChoice::Ordering { ordered },
    };
    assert!(propose_single(&scope, &reply(objects[..1].to_vec())).is_err());
    propose_single(&scope, &reply(objects.iter().rev().cloned().collect()))
        .unwrap()
        .candidate()
        .state()
        .clone()
}

#[test]
fn ordinary_activation_offers_all_sacrifice_pairs_and_pays_before_resolution() {
    let food = compile(vec![face(
        "Test Automaton",
        "Artifact Creature — Elf",
        "{1}",
        "",
        Some(("1", "1")),
    )]);
    for paid in [false, true] {
        let source = if paid {
            face(
                "Sai, Master Thopterist",
                "Legendary Creature — Human Artificer",
                "{2}{U}",
                "Whenever you cast an artifact spell, create a 1/1 colorless Thopter artifact creature token with flying.\n{1}{U}, Sacrifice two artifacts: Draw a card.",
                Some(("1", "4")),
            )
        } else {
            face(
                "Tooth and Claw",
                "Enchantment",
                "{3}{R}",
                "Sacrifice two creatures: Create a 3/1 red Beast creature token named Carnivore.",
                None,
            )
        };
        let board = ObjectDestination::Battlefield { controller: SEAT_A };
        let mut cards = vec![
            seed_card(1, SEAT_A, board, compile(vec![source])),
            seed_card(
                2,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                food.clone(),
            ),
            seed_card(3, SEAT_A, ObjectDestination::LibraryTop, food.clone()),
        ];
        cards.extend((4..=13).map(|id| seed_card(id, SEAT_A, board, food.clone())));
        let (game, display) = fixture(cards, &[(ManaType::Blue, 2)], SEAT_A);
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
        let object = snapshot
            .visible_objects
            .iter()
            .find(|o| o.handle == handle(1))
            .unwrap();
        let ability = object
            .abilities
            .iter()
            .find(|a| !a.object_cost_steps.is_empty())
            .unwrap_or_else(|| panic!("missing sacrifice quote, paid={paid}"));
        assert_eq!(ability.can_activate, Some(true));
        assert!(
            ability
                .input
                .as_ref()
                .is_some_and(|input| input.selected_cost)
        );
        let [step] = &ability.object_cost_steps[..] else {
            panic!("one sacrifice group")
        };
        assert!(step.kind == crate::player_wire::PlayerObjectCostKind::Sacrifice);
        assert_eq!(step.count, 2);
        assert_eq!(step.candidates.len(), 10);
        assert!((4..=13).all(|i| step.candidates.contains(&handle(i))));
        let action = |ids: &[u64]| PlayerAction::ActivateWithCostObjects {
            source: object.handle.clone(),
            ability: ability.handle.clone(),
            payment: ability.activation.as_ref().unwrap().payment.clone(),
            objects: ids.iter().copied().map(handle).collect(),
            target: None,
        };
        for ids in [&[4][..], &[4, 4], &[4, 2], &[4, 5, 6]] {
            assert!(propose_single(&scope, &action(ids)).is_err());
        }
        for a in 4..=13 {
            for b in 4..a {
                let accepted = propose_single(&scope, &action(&[a, b])).unwrap();
                let stack = &order_sacrifices(accepted.candidate().state(), &display);
                assert_eq!(
                    stack.execution().mana(SEAT_A, ManaType::Blue),
                    if paid { 0.into() } else { 2.into() }
                );
                let zones = |state: &GameState, id| {
                    let cards = state.execution().window().cards();
                    cards
                        .get(cards.current_identity(CardId(id)).unwrap())
                        .unwrap()
                        .zone()
                };
                assert_eq!(zones(stack, 3), ObjectZone::Library(SEAT_A));
                for id in 4..=13 {
                    assert_eq!(
                        zones(stack, id),
                        if id == a || id == b {
                            ObjectZone::Graveyard(SEAT_A)
                        } else {
                            ObjectZone::Battlefield
                        }
                    );
                }
                if a == 13 && b == 12 {
                    let done = resolve(stack);
                    if paid {
                        assert_eq!(zones(&done, 3), ObjectZone::Hand(SEAT_A));
                    } else {
                        let evaluated = done.execution().evaluated_characteristics().unwrap();
                        let token = done
                            .execution()
                            .window()
                            .cards()
                            .iter()
                            .find(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
                            .unwrap();
                        let pt = &evaluated
                            .get(token.id())
                            .unwrap()
                            .power_toughness
                            .as_ref()
                            .unwrap()
                            .derived;
                        assert_eq!(pt.power, 3.into());
                        assert_eq!(pt.toughness, 1.into());
                    }
                }
            }
        }
        assert_eq!(game.execution().mana(SEAT_A, ManaType::Blue), 2.into());
        assert!(game.execution().window().entries().is_empty());
    }
}

#[test]
fn ordinary_activation_keeps_payments_separate_from_the_target() {
    let source = compile(vec![face(
        "Krark-Clan Engineers",
        "Creature — Goblin Artificer",
        "{3}{R}",
        "{R}, Sacrifice two artifacts: Destroy target artifact.",
        Some(("2", "2")),
    )]);
    let artifact = compile(vec![face(
        "Test Automaton",
        "Artifact Creature — Elf",
        "{1}",
        "",
        Some(("1", "1")),
    )]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, board, source),
            seed_card(2, SEAT_A, board, artifact.clone()),
            seed_card(3, SEAT_A, board, artifact.clone()),
            seed_card(
                4,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                artifact,
            ),
        ],
        &[(ManaType::Red, 1)],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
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
    let ability = view
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| o.handle == handle(1))
        .unwrap()
        .abilities
        .first()
        .unwrap();
    let [step] = &ability.object_cost_steps[..] else {
        panic!("one sacrifice group")
    };
    assert_eq!(step.count, 2);
    assert_eq!(step.candidates.len(), 2);
    assert!(!step.candidates.contains(&handle(4)));
    let target = PlayerTarget::Object { handle: handle(4) };
    let price = ability.activation.as_ref().unwrap();
    assert!(price.targets.as_ref().unwrap().contains(&target));
    let mut action = PlayerAction::ActivateWithCostObjects {
        source: handle(1),
        ability: ability.handle.clone(),
        payment: price.payment.clone(),
        objects: vec![handle(3), handle(2)],
        target: Some(target),
    };
    let accepted = propose_single(&scope, &action).unwrap();
    let stack = &order_sacrifices(accepted.candidate().state(), &display);
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
    let zone = |state: &GameState, id| {
        let cards = state.execution().window().cards();
        cards
            .get(cards.current_identity(CardId(id)).unwrap())
            .unwrap()
            .zone()
    };
    assert_eq!(zone(stack, 2), ObjectZone::Graveyard(SEAT_A));
    assert_eq!(zone(stack, 3), ObjectZone::Graveyard(SEAT_A));
    assert_eq!(zone(stack, 4), ObjectZone::Battlefield);
    assert_eq!(zone(&resolve(stack), 4), ObjectZone::Graveyard(SEAT_B));
    if let PlayerAction::ActivateWithCostObjects { target, .. } = &mut action {
        *target = None;
    }
    assert!(propose_single(&scope, &action).is_err());
}

#[test]
fn adventure_keeps_its_own_x_range() {
    let spell = compile(vec![
        face(
            "Traveller",
            "Creature — Elf",
            "{4}{G}",
            "",
            Some(("2", "2")),
        ),
        face(
            "Journey",
            "Sorcery — Adventure",
            "{X}{B}",
            "Each opponent loses X life.",
            None,
        ),
    ]);
    let (state, display) = fixture(
        vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)],
        &[(ManaType::Black, 3)],
        SEAT_A,
    );
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let prices = offer.cost_options.as_ref().unwrap();
    assert_eq!(
        prices.iter().filter_map(|p| p.x).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    for price in prices {
        assert!(price.adventure);
        let x = i64::from(price.x.unwrap());
        let accepted = propose_single(&scope, &cast(&offer.source, price)).unwrap();
        let done = resolve(accepted.candidate().state());
        assert_eq!(done.execution().life_total(SEAT_B), Some(&(20 - x).into()));
        let cards = done.execution().window().cards();
        assert_eq!(
            cards
                .get(cards.current_identity(CardId(1)).unwrap())
                .unwrap()
                .zone(),
            ObjectZone::Exile
        );
    }
}

#[test]
fn mixed_zone_offer_includes_public_exile_and_excludes_foretold_cards() {
    use ObjectDestination::{Exile, Graveyard, Hand};
    use spellwake_engine::mana::{ManaPayment, ManaSpend};

    let text = "Return target instant or sorcery card from your graveyard or exiled card with flashback you own to your hand. Add {R}.";
    let spell = compile(vec![face("Retrieval", "Sorcery", "{3}{R}", text, None)]);
    let instant = compile(vec![face("Study", "Instant", "{U}", "Draw a card.", None)]);
    let mut flashback = instant.clone();
    flashback.flashback = Some(ManaCost::one(ManaType::Blue));
    let mut hidden = flashback.clone();
    hidden.exile_action = Some(ExileAction::Foretell {
        price: ManaCost::one(ManaType::Blue),
        x_symbols: 0,
    });
    let (initial, display) = fixture(
        vec![
            seed_card(1, SEAT_A, Hand, spell),
            seed_card(2, SEAT_A, Graveyard, instant.clone()),
            seed_card(3, SEAT_A, Exile, flashback.clone()),
            seed_card(4, SEAT_B, Exile, flashback),
            seed_card(5, SEAT_A, Exile, instant),
            seed_card(6, SEAT_A, Hand, hidden),
        ],
        &[(ManaType::Red, 6)],
        SEAT_A,
    );
    let id = |game: &GameState, card| {
        game.execution()
            .window()
            .cards()
            .current_identity(CardId(card))
            .unwrap()
    };
    let game = initial
        .advance(GameInput {
            basis: initial.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Foretell {
                source: id(&initial, 6),
                payment: Some(ManaPayment {
                    from_lots: BTreeMap::new(),
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Red,
                        amount: 2.into(),
                    }],
                }),
            },
        })
        .unwrap()
        .into_state();
    let display = display.with_card("Retrieval", "{3}{R}", text);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let zones = snapshot
        .zones
        .iter()
        .map(|z| (z.handle().as_str(), z.zone_type()))
        .collect();
    let candidates = collect_candidate_targets(snapshot, &zones);
    let target = |n| PlayerTarget::Object {
        handle: scope.handle_of_object(id(&game, n)).unwrap(),
    };
    assert!(!candidates.contains(&target(6)));
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    let targets = offer.targets.as_ref().unwrap();
    assert_eq!(targets.len(), 2);
    for n in 2..=6 {
        let legal = matches!(n, 2 | 3);
        assert_eq!(targets.contains(&target(n)), legal, "offer for card {n}");
        let action = PlayerAction::CastTargeted {
            source: offer.source.clone(),
            target: target(n),
            payment: offer.payment.clone(),
        };
        let wire = serde_json::to_vec(&action).unwrap();
        let submission = propose_single(&scope, &serde_json::from_slice(&wire).unwrap());
        assert_eq!(submission.is_ok(), legal, "submission for card {n}");
        if let Ok(accepted) = submission {
            let after = resolve(accepted.candidate().state());
            let cards = after.execution().window().cards();
            assert_eq!(
                cards.get(id(&after, n)).unwrap().zone(),
                ObjectZone::Hand(SEAT_A)
            );
            assert_eq!(after.execution().mana(SEAT_A, ManaType::Red), 1.into());
        }
    }
}

#[test]
fn aftermath_right_x() {
    let spell = compile(vec![
        face(
            "Cut",
            "Sorcery",
            "{1}{R}",
            "Cut deals 4 damage to target creature.",
            None,
        ),
        face(
            "Ribbons",
            "Sorcery",
            "{X}{B}{B}",
            "Aftermath\nEach opponent loses X life.",
            None,
        ),
    ]);
    let setup = |zone, active| {
        fixture(
            vec![seed_card(1, SEAT_A, zone, spell.clone())],
            &[(ManaType::Black, 4)],
            active,
        )
    };
    let (state, display) = setup(ObjectDestination::Graveyard, SEAT_A);
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let prices = offer.cost_options.as_ref().unwrap();
    assert_eq!(
        prices.iter().filter_map(|p| p.x).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    for price in prices {
        assert!(price.face == Some(PlayerCastFace::SplitRight));
        let x = i64::from(price.x.unwrap());
        let accepted = propose_single(&scope, &cast(&offer.source, price)).unwrap();
        let stack = accepted.candidate().state();
        assert_eq!(
            stack.execution().mana(SEAT_A, ManaType::Black),
            (2 - x).into()
        );
        let done = resolve(stack);
        assert_eq!(done.execution().life_total(SEAT_B), Some(&(20 - x).into()));
        let cards = done.execution().window().cards();
        assert_eq!(
            cards
                .get(cards.current_identity(CardId(1)).unwrap())
                .unwrap()
                .zone(),
            ObjectZone::Exile
        );
    }
    for (zone, active) in [
        (ObjectDestination::Hand, SEAT_A),
        (ObjectDestination::Graveyard, SEAT_B),
    ] {
        let (mut game, display) = setup(zone, active);
        if active == SEAT_B {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: SEAT_B,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
        }
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let handle = &view.snapshot().visible_objects[0].handle;
        assert!(propose_single(&scope, &cast(handle, &prices[2])).is_err());
        assert_eq!(game.execution().mana(SEAT_A, ManaType::Black), 4.into());
        assert!(game.execution().window().entries().is_empty());
    }
}

#[test]
fn kicker_can_become_affordable_only_after_life_reduction() {
    let spell = compile(vec![face(
        "Ember Wizard",
        "Creature — Wizard",
        "{R}",
        "Kicker {R}",
        Some(("1", "1")),
    )]);
    let reducer = compile(vec![face(
        "Instinct",
        "Creature — Wizard",
        "{3}{R}",
        "As an additional cost to cast red permanent spells, you may pay 2 life. Those spells cost {R} less to cast if you paid life this way. This effect reduces only the amount of red mana you pay.",
        Some(("2", "2")),
    )]);
    for active in [true, false] {
        let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell.clone())];
        if active {
            cards.push(seed_card(
                2,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                reducer.clone(),
            ));
        }
        let (state, display) = fixture(cards, &[(ManaType::Red, 1)], SEAT_A);
        let mut scope = scope_for(&state, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&state), &display)
            .unwrap();
        let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
        let kicked = offer
            .cost_options
            .iter()
            .flatten()
            .find(|opt| !opt.additional.is_empty());
        assert!(offer.kicker_options.is_none());
        if !active {
            assert!(kicked.is_none());
            let insufficient = PlayerAction::CastWithResources {
                source: offer.source.clone(),
                target: None,
                face: None,
                adventure: false,
                payment: None,
                additional: vec![crate::player_wire::PlayerAdditionalCost {
                    index: 0,
                    times: RulesCount::try_from("1".to_owned()).unwrap(),
                }],
                intent: None,
                chosen_x: None,
                resources: vec![],
                hybrid_choices: vec![],
                fixed_targets: vec![],
                permanent_targets: vec![],
                slot_targets: vec![],
                target_division: vec![],
                modes: vec![],
                use_alternative: false,
                gift_recipient_seat_id: None,
                sticker_kicker: false,
            };
            assert!(propose_single(&scope, &insufficient).is_err());
            assert_eq!(state.execution().mana(SEAT_A, ManaType::Red), 1.into());
            assert_eq!(state.execution().life_total(SEAT_A), Some(&20.into()));
            assert!(state.execution().window().entries().is_empty());
            continue;
        }
        let quote = kicked.expect("one red and two life");
        assert!(quote.intent.as_ref().unwrap().life_source.is_some());
        let mut action = cast(&offer.source, quote);
        let accepted = propose_single(&scope, &action).unwrap();
        assert_eq!(
            accepted
                .candidate()
                .state()
                .execution()
                .mana(SEAT_A, ManaType::Red),
            0.into()
        );
        assert_eq!(
            accepted.candidate().state().execution().life_total(SEAT_A),
            Some(&18.into())
        );
        // The existing automatic allocation path infers this discount
        // from the missing pip. It must charge the same two life.
        let PlayerAction::CastWithResources { intent, .. } = &mut action else {
            panic!("kicked payment")
        };
        *intent = None;
        let inferred = propose_single(&scope, &action).unwrap();
        let paid = inferred.candidate().state().execution();
        assert_eq!(paid.life_total(SEAT_A), Some(&18.into()));
        assert_eq!(paid.mana(SEAT_A, ManaType::Red), 0.into());
        assert_eq!(state.execution().mana(SEAT_A, ManaType::Red), 1.into());
    }
}

#[test]
fn a_late_life_payment_is_the_only_witness_after_510_rejections() {
    let spell = compile(vec![face(
        "Ember Wizard",
        "Creature — Wizard",
        "{R}{R}{R}{R}{R}{R}{R}{R}{R}",
        "Haste",
        Some(("1", "1")),
    )]);
    let reducer = compile(vec![face(
        "Instinct",
        "Creature — Wizard",
        "{3}{R}",
        "As an additional cost to cast red permanent spells, you may pay 2 life. Those spells cost {R} less to cast if you paid life this way. This effect reduces only the amount of red mana you pay.",
        Some(("2", "2")),
    )]);
    for count in [8, 9] {
        let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell.clone())];
        cards.extend((2..=count + 1).map(|n| {
            seed_card(
                n,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                reducer.clone(),
            )
        }));
        let (game, display) = fixture(cards, &[], SEAT_A);
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let offers = view.snapshot().cast_offers.as_deref().unwrap_or_default();
        if count == 8 {
            assert!(offers.is_empty());
            continue;
        }
        let offer = &offers[0];
        let price = offer
            .cost_options
            .iter()
            .flatten()
            .find(|option| {
                option
                    .intent
                    .as_ref()
                    .is_some_and(|intent| intent.extra_life_sources.len() == 8)
            })
            .expect("all nine sources are needed");
        let action = cast(&offer.source, price);
        let mut short = action.clone();
        let PlayerAction::CastWithResources {
            intent: Some(intent),
            ..
        } = &mut short
        else {
            panic!("life payment")
        };
        intent.extra_life_sources.pop();
        assert!(propose_single(&scope, &short).is_err());
        assert_eq!(game.execution().life_total(SEAT_A), Some(&20.into()));
        let paid = propose_single(&scope, &action).unwrap();
        assert_eq!(
            paid.candidate().state().execution().life_total(SEAT_A),
            Some(&2.into())
        );
    }
}

#[test]
fn two_optional_counter_payments_reach_every_page_without_a_product_of_offers() {
    let spell = compile(vec![face(
        "Ember Wizard",
        "Creature — Wizard",
        "{R}",
        "Haste",
        Some(("1", "1")),
    )]);
    let chorus = compile(vec![face(
        "Chorus",
        "Creature — Dryad",
        "{4}{G}{G}{W}{W}",
        "As an additional cost to cast creature spells, you may pay any amount of mana. If you do, that creature enters with that many additional +1/+1 counters on it.",
        Some(("3", "8")),
    )]);
    let field = ObjectDestination::Battlefield { controller: SEAT_A };
    let (game, display) = fixture(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
            seed_card(2, SEAT_A, field, chorus.clone()),
            seed_card(3, SEAT_A, field, chorus),
        ],
        &[(ManaType::Red, 45)],
        SEAT_A,
    );
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let surface = view.legal_surface().unwrap();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    let first = scope
        .handle_of_object(
            game.execution()
                .window()
                .cards()
                .current_identity(CardId(2))
                .unwrap(),
        )
        .unwrap();
    let second = scope
        .handle_of_object(
            game.execution()
                .window()
                .cards()
                .current_identity(CardId(3))
                .unwrap(),
        )
        .unwrap();
    assert!(offer.has_more_prices);
    let mut rows = offer.cost_options.clone().unwrap();
    let mut cursor = None;
    let mut captures = vec![];
    loop {
        let page = prices::resolve(surface, &scope, snapshot, &offer.source, cursor.as_ref())
            .unwrap()
            .unwrap()
            .page;
        captures.push(
            serde_json::json!({"basis":snapshot.basis,"viewerSeatId":snapshot.viewer_seat_id,
            "source":offer.source,"from":cursor,"options":page.options,"cursor":page.cursor}),
        );
        rows.extend(page.options);
        assert!(captures.len() < 100);
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    let mut seen = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for option in rows {
        assert!(ids.insert(option.id.clone()));
        let amount = |handle: &PlayerHandle| {
            option
                .intent
                .as_ref()
                .and_then(|intent| {
                    if intent.counter_source.as_ref() == Some(handle) {
                        intent.counter_mana
                    } else {
                        intent
                            .extra_counter_payments
                            .iter()
                            .find(|(owner, _)| owner == handle)
                            .map(|(_, value)| *value)
                    }
                })
                .unwrap_or(0)
        };
        let pair = (amount(&first), amount(&second));
        assert!(seen.insert(pair));
        if pair == (22, 22) {
            let mut action = cast(&offer.source, &option);
            let legal = propose_single(&scope, &action).unwrap();
            let stack = legal.candidate().state();
            assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
            let done = resolve(stack);
            let id = done
                .execution()
                .window()
                .cards()
                .current_identity(CardId(1))
                .unwrap();
            assert_eq!(
                done.execution()
                    .counters_of_kind(id, spellwake_engine::effects::CounterKind::PlusOne),
                44.into()
            );
            let PlayerAction::CastWithResources {
                intent: Some(intent),
                ..
            } = &mut action
            else {
                panic!("paid modifiers")
            };
            intent.extra_counter_payments[0].1 += 1;
            assert!(propose_single(&scope, &action).is_err());
        }
    }
    assert_eq!(
        seen,
        (0..=44)
            .flat_map(|a| (0..=44 - a).map(move |b| (a, b)))
            .collect()
    );
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Red), 45.into());
    assert!(
        prices::resolve(surface, &scope, snapshot, &second, None)
            .unwrap()
            .is_none()
    );
    if let Some(path) = std::env::var_os("SPELLWAKE_PRICE_PAGES_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "offer":offer,"first":first,"second":second,"pages":captures,
            }))
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn independent_kickers_quote_both_with_a_counter() {
    let mage = compile(vec![face(
        "Thornscape Battlemage",
        "Creature — Elf Wizard",
        "{2}{G}",
        "Kicker {R} and/or {W}\nWhen this creature enters, if it was kicked with its {R} kicker, it deals 2 damage to any target.\nWhen this creature enters, if it was kicked with its {W} kicker, destroy target artifact.",
        Some(("2", "2")),
    )]);
    let chorus = compile(vec![face(
        "Chorus of the Conclave",
        "Legendary Creature — Dryad",
        "{4}{G}{G}{W}{W}",
        "Forestwalk\nAs an additional cost to cast creature spells, you may pay any amount of mana. If you do, that creature enters with that many additional +1/+1 counters on it.",
        Some(("3", "8")),
    )]);
    let (state, display) = fixture(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, mage),
            seed_card(
                2,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                chorus,
            ),
            seed_card(
                3,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                named(Program::artifact(None, vec![]), "Relic"),
            ),
        ],
        &[
            (ManaType::Green, 4),
            (ManaType::Red, 1),
            (ManaType::White, 1),
        ],
        SEAT_A,
    );
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    assert!(offer.kicker_options.is_none());
    let prices = offer.cost_options.as_ref().unwrap();
    for mask in 0_u32..4 {
        let max_counters = 3 - mask.count_ones();
        for amount in 0..=max_counters + 1 {
            let quoted = prices.iter().find(|p| {
                let kicked = p.additional.iter().fold(0, |m, a| m | (1 << a.index));
                kicked == mask
                    && p.intent.as_ref().and_then(|i| i.counter_mana).unwrap_or(0) == amount
            });
            if amount > max_counters {
                assert!(quoted.is_none(), "unaffordable counter price");
                continue;
            }
            let price = quoted.expect("kicker subset and counter price");
            let mut action = cast(&offer.source, price);
            let accepted = propose_single(&scope, &action).unwrap();
            let stack = accepted.candidate().state();
            let remaining = [ManaType::Green, ManaType::White, ManaType::Red]
                .into_iter()
                .map(|color| stack.execution().mana(SEAT_A, color).to_usize().unwrap())
                .sum::<usize>();
            assert_eq!(remaining, (max_counters - amount) as usize);
            if mask == 3 && amount == 1 {
                let PlayerAction::CastWithResources {
                    payment: Some(pay), ..
                } = &mut action
                else {
                    panic!("six mana")
                };
                pay.spend.pop();
                assert!(propose_single(&scope, &action).is_err());
                assert!(state.execution().window().entries().is_empty());
                let done = resolve(stack);
                let cards = done.execution().window().cards();
                let id = cards.current_identity(CardId(1)).unwrap();
                assert_eq!(cards.get(id).unwrap().zone(), ObjectZone::Battlefield);
                let evaluated = done.execution().evaluated_characteristics().unwrap();
                let pt = &evaluated
                    .get(id)
                    .unwrap()
                    .power_toughness
                    .as_ref()
                    .unwrap()
                    .derived;
                assert_eq!(pt.power, 3.into());
                assert_eq!(pt.toughness, 3.into());
                assert_eq!(
                    done.execution()
                        .counters_of_kind(id, spellwake_engine::effects::CounterKind::PlusOne),
                    1.into()
                );
                assert_eq!(done.execution().waiting_triggers().count(), 2);
            }
        }
    }
}

fn divided_fixture(bearer_controller: Option<SeatId>) -> (GameState, TestDisplay) {
    divided_board(bearer_controller, vec![])
}

fn divided_board(
    bearer_controller: Option<SeatId>,
    mut extra: Vec<SeedCard>,
) -> (GameState, TestDisplay) {
    let spell = compile(vec![face(
        "Magma Opus",
        "Instant",
        "{6}{U}{R}",
        "Magma Opus deals 4 damage divided as you choose among any number of targets. Tap two target permanents. Create a 4/4 blue and red Elemental creature token. Draw two cards.\n{U/R}{U/R}, Discard this card: Create a Treasure token.",
        None,
    )]);
    let other = ObjectDestination::Battlefield { controller: SEAT_B };
    let land = || {
        named(
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            "Forest",
        )
    };
    let mut cards = vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
        seed_card(
            2,
            SEAT_B,
            other,
            named(
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
                "Bear",
            ),
        ),
        seed_card(3, SEAT_B, other, land()),
        seed_card(4, SEAT_B, other, land()),
        seed_card(5, SEAT_A, ObjectDestination::LibraryTop, land()),
        seed_card(6, SEAT_A, ObjectDestination::LibraryTop, land()),
    ];
    cards.append(&mut extra);
    if let Some(controller) = bearer_controller {
        cards.push(seed_card(
            7,
            SEAT_B,
            ObjectDestination::Battlefield { controller },
            compile(vec![face(
                "Standard Bearer",
                "Creature — Human Flagbearer",
                "{1}{W}",
                "While an opponent is choosing targets as part of casting a spell they control or activating an ability they control, that player must choose at least one Flagbearer on the battlefield if able.",
                Some(("1", "1")),
            )]),
        ));
    }
    fixture(
        cards,
        &[
            (ManaType::Colourless, 6),
            (ManaType::Blue, 1),
            (ManaType::Red, 1),
        ],
        SEAT_A,
    )
}

fn required_creature(id: u64, controller: SeatId, subtype: &str) -> SeedCard {
    seed_card(
        id,
        controller,
        ObjectDestination::Battlefield { controller },
        compile(vec![face(
            &format!("Test {subtype}"),
            &format!("Creature — {subtype}"),
            "{W}",
            &format!(
                "While an opponent is choosing targets as part of casting a spell they control or activating an ability they control, that player must choose at least one {subtype} on the battlefield if able."
            ),
            Some(("1", "1")),
        )]),
    )
}

#[test]
fn must_target_excludes_a_teammate_in_two_headed_giant() {
    use spellwake_engine::variants::{TableVariant, TeamId};
    let teammate = SeatId(18);
    let other = SeatId(5);
    let mut seed = GameSeed::with_uniform_life(
        vec![SEAT_A, teammate, SEAT_B, other],
        SEAT_A,
        vec![required_creature(1, teammate, "Elf")],
        vec![CardId(1)],
        vec![],
        30.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab(),
        Arc::new(NameRules::literal_names()),
    );
    seed.table_variant = TableVariant::TwoHeadedGiant;
    seed.seat_teams = BTreeMap::from([
        (SEAT_A, TeamId(0)),
        (teammate, TeamId(0)),
        (SEAT_B, TeamId(1)),
        (other, TeamId(1)),
    ]);
    let game = GameState::initialize_scheduled(
        GameId(77),
        test_context(&vocab()),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let game = game.execution();
    let current = game.evaluated_characteristics_shared().unwrap();
    for (seat, count) in [(SEAT_A, 0), (teammate, 0), (SEAT_B, 1), (other, 1)] {
        assert_eq!(game.must_target_sets(seat, &current).len(), count);
    }
}

#[test]
fn own_and_opposing_requirements_preserve_all_independent_target_sets() {
    for controller in [SEAT_A, SEAT_B] {
        let spell = compile(vec![face(
            "Hex",
            "Sorcery",
            "{4}{B}{B}",
            "Destroy six target creatures.",
            None,
        )]);
        let mut cards = vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
            required_creature(2, controller, "Elf"),
        ];
        cards.extend((3..=13).map(|id| {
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
        let (game, display) = fixture(cards, &[(ManaType::Black, 6)], SEAT_A);
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
        let slots = offer.slots.as_ref().unwrap();
        assert_eq!(slots.len(), 6);
        assert!(slots.iter().all(|slot| slot.targets.len() == 12));
        let domain = &slots[0].targets;
        let id = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(2))
            .unwrap();
        let elf = PlayerTarget::Object {
            handle: scope.handle_of_object(id).unwrap(),
        };
        if controller == SEAT_A {
            assert!(slots[0].require_each_of.is_empty());
            continue;
        }
        assert!(slots[0].require_each_of == vec![vec![elf.clone()]]);
        let sample = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .as_ref()
            .unwrap();
        let mut accepted = Vec::new();
        for mask in (0u16..4096).filter(|m| m.count_ones() == 6) {
            let mut action = sample.clone();
            let PlayerAction::CastWithResources {
                permanent_targets, ..
            } = &mut action
            else {
                panic!("flat cast")
            };
            *permanent_targets = (0..12)
                .rev()
                .filter(|i| mask & (1 << *i) != 0)
                .map(|i| domain[i].clone())
                .collect();
            let expected = permanent_targets.contains(&elf);
            let legal = propose_single(&scope, &action).is_ok();
            assert_eq!(legal, expected);
            if legal {
                accepted.push(mask);
            }
        }
        assert_eq!(accepted.len(), 462);
        if let Some(path) = std::env::var_os("SPELLWAKE_REQUIRED_COVERAGE_OUTPUT") {
            std::fs::write(
                path,
                serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":accepted}))
                    .unwrap(),
            )
            .unwrap();
        }
        assert_eq!(game.execution().mana(SEAT_A, ManaType::Black), 6.into());
        assert!(game.execution().window().entries().is_empty());
    }
}

#[test]
fn divided_and_fixed_targets_cover_nine_separate_obligations() {
    use spellwake_engine::program::{
        MultiTargetSpec, SingleTargetKind, TargetBound, TargetSlotSpec, ValueExpr,
    };
    use spellwake_engine::toolbox::{
        BindingId, DealDamageSpec, MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp,
    };
    let total = ValueExpr::literal(2);
    let spec = MultiTargetSpec::new(vec![
        TargetSlotSpec::new(
            SingleTargetKind::SINGLE_CREATURE,
            TargetBound::Fixed(1),
            TargetBound::Fixed(2),
            BindingId(1),
        ),
        TargetSlotSpec::new(
            SingleTargetKind::SINGLE_CREATURE,
            TargetBound::Fixed(8),
            TargetBound::Fixed(8),
            BindingId(2),
        ),
    ])
    .with_division_slot(0, total.clone());
    let body = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(spec)),
        vec![
            Instruction::DealDamage(Box::new(DealDamageSpec::divided(total, Some(2)))),
            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Bound(BindingId(2)),
                ObjectMutation::TapState(TapStateOp::Set(true)),
            ))),
        ],
    );
    let spell = Program::instant(ManaCost::generic(1.into()), body);
    let mut cards = vec![seed_card(
        1,
        SEAT_A,
        ObjectDestination::Hand,
        named(spell, "Divide and tap"),
    )];
    cards.extend(
        [
            "Artificer",
            "Bear",
            "Beast",
            "Cleric",
            "Dryad",
            "Elf",
            "Elemental",
            "Goblin",
            "Wizard",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, subtype)| required_creature(2 + i as u64, SEAT_B, subtype)),
    );
    let (game, display) = fixture(cards, &[(ManaType::Blue, 1)], SEAT_A);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 9);
    assert_eq!(slots[0].require_each_of.len(), 9);
    let sample = view.legal_surface().unwrap().castable_spells[0]
        .sample_action
        .as_ref()
        .unwrap();
    assert!(propose_single(&scope, sample).is_ok());
    let target = |n| {
        let id = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(n))
            .unwrap();
        PlayerTarget::Object {
            handle: scope.handle_of_object(id).unwrap(),
        }
    };
    let attempt = |damage, tap: Vec<_>| {
        let mut action = sample.clone();
        let PlayerAction::CastWithResources {
            slot_targets,
            target_division,
            ..
        } = &mut action
        else {
            panic!("expected a grouped cast")
        };
        *slot_targets = vec![vec![target(damage)], tap];
        *target_division = vec![2.into()];
        propose_single(&scope, &action)
    };
    let others = (2..10).rev().map(target).collect::<Vec<_>>();
    assert!(attempt(2, others.clone()).is_err());
    assert!(attempt(10, others[1..].to_vec()).is_err());
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(game.execution().mana(SEAT_A, ManaType::Blue), 1.into());
    let accepted = attempt(10, others.clone()).unwrap();
    let state = accepted.candidate().state();
    assert_eq!(state.execution().mana(SEAT_A, ManaType::Blue), 0.into());
    let done = resolve(state);
    let field = done.execution().window().cards();
    for id in 2..=10 {
        let object = field
            .get(field.current_identity(CardId(id)).unwrap())
            .unwrap();
        if id == 10 {
            assert_eq!(object.zone(), ObjectZone::Graveyard(SEAT_B));
        } else {
            assert_eq!(object.tapped(), Some(true));
        }
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_WIDE_DIVISION_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "offer":offer, "damage":target(10), "others":others,
            }))
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn four_distinct_target_requirements_can_share_one_paid_announcement() {
    let extra = ["Elf", "Wizard", "Elemental"]
        .into_iter()
        .enumerate()
        .map(|(i, subtype)| required_creature(8 + i as u64, SEAT_B, subtype))
        .collect();
    let (game, display) = divided_board(Some(SEAT_B), extra);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    let division = slots[0].division.as_ref().unwrap();
    assert!(division.require_one_of.is_empty());
    assert_eq!(slots[0].require_each_of.len(), 4);
    let target = |n| {
        let id = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(n))
            .unwrap();
        PlayerTarget::Object {
            handle: scope.handle_of_object(id).unwrap(),
        }
    };
    let sample = view.legal_surface().unwrap().castable_spells[0]
        .sample_action
        .as_ref()
        .unwrap();
    assert!(propose_single(&scope, sample).is_ok());
    for (a, b, legal) in [(9, 10, true), (10, 9, true), (3, 9, false), (9, 7, false)] {
        let mut action = sample.clone();
        let PlayerAction::CastWithResources {
            slot_targets,
            target_division,
            ..
        } = &mut action
        else {
            panic!("grouped cast")
        };
        *slot_targets = vec![vec![target(8), target(7)], vec![target(a), target(b)]];
        *target_division = vec![1.into(), 3.into()];
        let result = propose_single(&scope, &action);
        assert_eq!(result.is_ok(), legal);
        if let Ok(candidate) = result {
            assert_eq!(
                candidate
                    .candidate()
                    .state()
                    .execution()
                    .mana(SEAT_A, ManaType::Colourless),
                0.into()
            );
        }
        assert_eq!(
            game.execution().mana(SEAT_A, ManaType::Colourless),
            6.into()
        );
        assert!(game.execution().window().entries().is_empty());
    }
}

#[test]
fn must_target_is_satisfied_across_divided_and_fixed_groups() {
    for controller in [SEAT_B, SEAT_A] {
        let (game, display) = divided_fixture(Some(controller));
        let mut scope = scope_for(&game, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&game), &display)
            .unwrap();
        let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
        let slots = offer.slots.as_ref().unwrap();
        let target = |n| {
            let id = game
                .execution()
                .window()
                .cards()
                .current_identity(CardId(n))
                .unwrap();
            PlayerTarget::Object {
                handle: scope.handle_of_object(id).unwrap(),
            }
        };
        let required = &slots[0].division.as_ref().unwrap().require_one_of;
        if controller == SEAT_B {
            assert!(required.as_slice() == [target(7)]);
        } else {
            assert!(required.is_empty());
        }
        let sample = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .as_ref()
            .unwrap();
        assert!(propose_single(&scope, sample).is_ok());
        for (damage, tap) in [(2, 4), (7, 4), (2, 7), (7, 7)] {
            let mut action = sample.clone();
            let PlayerAction::CastWithResources {
                slot_targets,
                target_division,
                ..
            } = &mut action
            else {
                panic!("grouped payment")
            };
            assert!(slots[0].targets.contains(&target(damage)));
            assert!(slots[1].targets.contains(&target(3)));
            assert!(slots[2].targets.contains(&target(tap)));
            *slot_targets = vec![vec![target(damage)], vec![target(3), target(tap)]];
            *target_division = vec![4.into()];
            let result = propose_single(&scope, &action);
            if controller == SEAT_B && damage != 7 && tap != 7 {
                assert!(result.is_err());
                assert!(game.execution().window().entries().is_empty());
                for (color, expected) in [
                    (ManaType::Colourless, 6),
                    (ManaType::Blue, 1),
                    (ManaType::Red, 1),
                ] {
                    assert_eq!(game.execution().mana(SEAT_A, color), expected.into());
                }
            } else {
                let accepted = result.unwrap();
                let stack = accepted.candidate().state();
                for color in [ManaType::Colourless, ManaType::Blue, ManaType::Red] {
                    assert_eq!(stack.execution().mana(SEAT_A, color), 0.into());
                }
            }
        }
    }
}

#[test]
fn division_and_two_fixed_targets_resolve_separately() {
    let (game, display) = divided_fixture(None);
    let mut scope = scope_for(&game, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&game), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().unwrap();
    assert_eq!(
        slots.iter().filter_map(|s| s.group).collect::<Vec<_>>(),
        [0, 1, 1]
    );
    assert_eq!(slots[0].division.as_ref().unwrap().total, 4.into());
    let target = |n| {
        let id = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(n))
            .unwrap();
        PlayerTarget::Object {
            handle: scope.handle_of_object(id).unwrap(),
        }
    };
    let recipients = vec![
        target(2),
        PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
    ];
    assert!(recipients.iter().all(|t| slots[0].targets.contains(t)));
    assert!(slots[1].targets.contains(&target(3)) && slots[2].targets.contains(&target(4)));
    let attempt = |land, parts: Vec<i64>| {
        let mut action = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources {
            slot_targets,
            target_division,
            ..
        } = &mut action
        else {
            panic!("grouped payment")
        };
        *slot_targets = vec![recipients.clone(), vec![target(3), target(land)]];
        *target_division = parts.into_iter().map(Into::into).collect();
        propose_single(&scope, &action)
    };
    assert!(attempt(3, vec![2, 2]).is_err());
    assert!(attempt(4, vec![1, 2]).is_err());
    assert_eq!(
        game.execution().mana(SEAT_A, ManaType::Colourless),
        6.into()
    );
    let accepted = attempt(4, vec![2, 2]).unwrap();
    let stack = accepted.candidate().state();
    for color in [ManaType::Colourless, ManaType::Blue, ManaType::Red] {
        assert_eq!(stack.execution().mana(SEAT_A, color), 0.into());
    }
    let done = resolve(stack);
    let cards = done.execution().window().cards();
    let card = |n| {
        cards
            .get(cards.current_identity(CardId(n)).unwrap())
            .unwrap()
    };
    assert_eq!(card(2).zone(), ObjectZone::Graveyard(SEAT_B));
    assert_eq!(done.execution().life_total(SEAT_B), Some(&18.into()));
    assert!(card(3).tapped().unwrap() && card(4).tapped().unwrap());
}

#[test]
fn exact_division_survives_projection_rejection_and_resolution() {
    use spellwake_contracts::RulesInteger;
    let total = RulesInteger::try_from("1000000000000000000000000000000000".to_owned()).unwrap();
    let life = total.plus(&20.into());
    let body = ExecutableBody::new(
        BodyTarget::SINGLE_ANY_TARGET,
        vec![Instruction::DealDamage(Box::new(
            spellwake_engine::toolbox::DealDamageSpec::divided(
                spellwake_engine::program::ValueExpr::Literal(total.clone()),
                Some(2),
            ),
        ))],
    );
    let spell = named(Program::instant(ManaCost::free(), body), "Divide");
    let seed = GameSeed::with_uniform_life(
        vec![SEAT_A, SEAT_B],
        SEAT_A,
        vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)],
        vec![],
        vec![],
        life.clone(),
        CombatRules::UnrestrictedFreeForAll,
        test_vocab(),
        Arc::new(NameRules::literal_names()),
    );
    let state = GameState::initialize_scheduled(
        GameId(77),
        test_context(&test_vocab()),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let display = TestDisplay::new(&state).with_card("Divide", "{0}", "Divide damage.");
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = &view.snapshot().cast_offers.as_ref().unwrap()[0];
    let slot = &offer.slots.as_ref().unwrap()[0];
    let division = slot.division.as_ref().unwrap();
    assert_eq!(division.total, total);
    assert_eq!(division.maximum, 2);
    let sample = view.legal_surface().unwrap().castable_spells[0]
        .sample_action
        .as_ref()
        .unwrap();
    let attempt = |parts| {
        let mut action = sample.clone();
        let PlayerAction::CastWithResources {
            permanent_targets,
            target_division,
            ..
        } = &mut action
        else {
            panic!("expected a divided cast")
        };
        *permanent_targets = vec![
            PlayerTarget::Seat {
                seat_id: viewer_a(),
            },
            PlayerTarget::Seat {
                seat_id: viewer_b(),
            },
        ];
        *target_division = parts;
        let bytes = serde_json::to_vec(&action).unwrap();
        propose_single(&scope, &serde_json::from_slice(&bytes).unwrap())
    };
    assert!(attempt(vec![1.into(), 65534.into()]).is_err());
    assert!(attempt(vec![1.into(), total.clone()]).is_err());
    assert!(state.execution().window().entries().is_empty());
    let accepted = attempt(vec![3.into(), total.minus(&3.into())]).unwrap();
    let done = resolve(accepted.candidate().state());
    assert_eq!(
        done.execution().life_total(SEAT_A),
        Some(&life.minus(&3.into()))
    );
    assert_eq!(done.execution().life_total(SEAT_B), Some(&23.into()));
}
