//! Both seats project the same accepted native command through their own handle scope.
use super::*;
use spellwake_engine::{
    face_down::FaceUpAbility,
    mana::FloatingMana,
    program::ExileAction,
    turn::{Step, TurnStart},
};

fn setup_hidden() -> GameState {
    setup_face_up(FaceUpAbility::Morph(ManaCost::generic(0.into())))
}

fn setup_face_up(ability: FaceUpAbility) -> GameState {
    let mut printed = Program::creature(
        Some(ManaCost::generic(4.into())),
        5.into(),
        4.into(),
        BTreeSet::new(),
    );
    printed.face_up_abilities.push(ability);
    let mut second = printed.clone();
    second.exile_action = Some(ExileAction::Foretell {
        price: ManaCost::generic(1.into()),
        x_symbols: 0,
    });
    let mut setup = seed(vec![
        card(1, A, ObjectDestination::Hand, printed),
        card(2, A, ObjectDestination::Hand, second),
    ]);
    setup.mana.push(FloatingMana {
        player: A,
        mana_type: ManaType::Colourless,
        amount: 5.into(),
    });
    GameState::initialize_scheduled(
        GameId(90),
        context(&setup.creature_vocabulary),
        setup,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state()
}

fn spend(n: i64) -> Option<PlayerPayment> {
    Some(PlayerPayment {
        from_lots: Default::default(),
        exile_cast_type: None,
        alternative_cost_source: None,
        graveyard_permission: None,
        use_granted_flashback: false,
        restricted_mana: Vec::new(),
        spend: if n == 0 {
            vec![]
        } else {
            vec![ManaSpend {
                color: ManaColor::Colourless,
                amount: RulesCount::try_from(n.to_string()).unwrap(),
            }]
        },
    })
}

fn act(
    state: &GameState,
    viewer: Uuid,
    action: impl FnOnce(&mut NativeScope<'_>) -> PlayerAction,
) -> GameState {
    let mut access = scope(state, viewer);
    let action = action(&mut access);
    let original = command(&access, action);
    let proposed = access.propose(&original).unwrap();
    super::super::input_codec::verify(&access, &proposed);
    proposed.into_parts().3.into_state()
}

fn view(state: &GameState, viewer: Uuid) -> (PlayerSnapshot, Display) {
    let display = Display::default();
    let snapshot = scope(state, viewer).project(&metadata(), &display).unwrap();
    (snapshot, display)
}

fn compiled_morph(text: &str) -> Program {
    compiled_face_down_fixture("Creature — Goblin", Some("{R}"), text)
}

fn compiled_face_down_fixture(type_line: &str, cost: Option<&str>, text: &str) -> Program {
    use spellwake_content::{CatalogFace, InventoryCard};
    let name = "Morph fixture";
    let card = InventoryCard {
        scryfall_id: Uuid::from_u128(1).to_string(),
        oracle_id: Some(Uuid::from_u128(2).to_string()),
        name: name.into(),
        layout: "normal".into(),
        faces: vec![CatalogFace {
            name: name.into(),
            type_line: Some(type_line.into()),
            oracle_text: Some(text.into()),
            mana_cost: cost.map(str::to_owned),
            power: type_line.starts_with("Creature").then(|| "1".into()),
            toughness: type_line.starts_with("Creature").then(|| "1".into()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "morph-projection-test",
    };
    spellwake_card_programs::v2_lowering::compile_v2_with_reason(&card, &vocabulary()).unwrap()
}

fn cast_morph(printed: Program, other: Vec<Program>) -> GameState {
    let cards = std::iter::once(printed)
        .chain(other)
        .enumerate()
        .map(|(i, program)| card(i as u64 + 1, A, ObjectDestination::Hand, program))
        .collect();
    cast_morph_with_cards(cards)
}

fn cast_morph_with_cards(cards: Vec<spellwake_engine::effects::SeedCard>) -> GameState {
    let game = morph_main_phase(cards, 3);
    let cast = act(&game, viewer_a(), |v| PlayerAction::CastFaceDown {
        source: v.issue(NativeReference::Object(object(&game, 1))).unwrap(),
        appearance: PlayerFaceDownKind::Morph,
        payment: spend(3),
    });
    pass_both(&cast)
}

fn morph_main_phase(cards: Vec<spellwake_engine::effects::SeedCard>, mana: i64) -> GameState {
    face_down_main_phase(cards, &[(ManaType::Colourless, mana)])
}

fn face_down_main_phase(
    cards: Vec<spellwake_engine::effects::SeedCard>,
    mana: &[(ManaType, i64)],
) -> GameState {
    let mut setup = seed(cards);
    setup
        .mana
        .extend(mana.iter().map(|&(mana_type, amount)| FloatingMana {
            player: A,
            mana_type,
            amount: amount.into(),
        }));
    GameState::initialize_scheduled(
        GameId(90),
        context(&setup.creature_vocabulary),
        setup,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state()
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn discounted_face_up_cost_is_projected_and_debited_at_the_same_price() {
    let printed = compiled_morph(
        "Disguise {5}{R}. This cost is reduced by {1} for each instant and sorcery card in your graveyard.",
    );
    let instant = compiled_face_down_fixture("Instant", Some("{U}"), "Draw a card.");
    for (count, generic) in [(0, 5), (1, 4), (6, 0)] {
        let mut cards = vec![
            card(1, A, ObjectDestination::Hand, printed.clone()),
            card(2, B, ObjectDestination::Graveyard, instant.clone()),
        ];
        cards.extend(
            (0..count).map(|i| card(3 + i, A, ObjectDestination::Graveyard, instant.clone())),
        );
        let game = face_down_main_phase(
            cards,
            &[(ManaType::Colourless, 3 + generic), (ManaType::Red, 1)],
        );
        let cast = act(&game, viewer_a(), |v| PlayerAction::CastFaceDown {
            source: v.issue(NativeReference::Object(object(&game, 1))).unwrap(),
            appearance: PlayerFaceDownKind::Disguise,
            payment: spend(3),
        });
        let on_board = pass_both(&cast);
        assert!(
            view(&on_board, viewer_b())
                .0
                .visible_objects
                .iter()
                .all(|o| o.face_up_options.is_empty())
        );
        let mut viewer = scope(&on_board, viewer_a());
        let snapshot = project_test(&mut viewer).unwrap();
        let face = snapshot
            .visible_objects
            .iter()
            .find(|o| o.face_down.is_some())
            .unwrap();
        assert_eq!(
            String::from(face.face_up_options[0].generic.clone()),
            generic.to_string()
        );
        let action = snapshot.action_offers.iter().find(|o| {
            matches!(&o.action, PlayerAction::TurnFaceUp {source, ..} if source == &face.handle)
        }).expect("discounted payment").action.clone();
        let accepted = viewer.propose(&command(&viewer, action)).unwrap();
        super::super::input_codec::verify(&viewer, &accepted);
        let after = accepted.into_parts().3.into_state();
        assert_eq!(after.execution().mana(A, ManaType::Colourless), 0.into());
        assert_eq!(after.execution().mana(A, ManaType::Red), 0.into());
        assert!(
            after
                .execution()
                .window()
                .cards()
                .get(object(&after, 1))
                .unwrap()
                .face_down()
                .is_none()
        );
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn dynamic_face_up_object_counts_match_legal_subsets_without_disclosing_hand() {
    use spellwake_engine::{
        activated::{CostExileZone, ExtraActivationCost},
        program::{ObjectFilter, ResolvingPlayer, ValueExpr, ValueZone},
    };
    // A typed cost fixture varies the same quantity at announcement in each position.
    for exile in [false, true] {
        for needed in [0, 1, 2, 4] {
            let count_expr = Some(Box::new(ValueExpr::Count {
                zone: ValueZone::Hand(ResolvingPlayer::Controller),
                filter: Box::new(ObjectFilter::any()),
                controller_scope: None,
            }));
            let cost = if exile {
                ExtraActivationCost::ExileObjects {
                    zone: CostExileZone::Graveyard,
                    filter: ObjectFilter::creature(),
                    count: None,
                    count_expr,
                    exclude_source: true,
                    distinct_names: false,
                    share_card_type: false,
                }
            } else {
                ExtraActivationCost::SacrificePermanent {
                    filter: ObjectFilter::creature(),
                    count: None,
                    count_expr,
                    distinct_names: false,
                }
            };
            let creature = || Program::creature(None, 1.into(), 1.into(), BTreeSet::new());
            let mut morph = creature();
            morph.face_up_abilities.push(FaceUpAbility::MorphWithExtra {
                mana: ManaCost::free(),
                extra_costs: vec![cost],
            });
            let zone = if exile {
                ObjectDestination::Graveyard
            } else {
                ObjectDestination::Battlefield { controller: A }
            };
            let mut cards = vec![card(1, A, ObjectDestination::Hand, morph)];
            cards.extend((2..=4).map(|id| card(id, A, zone, creature())));
            cards.extend((0..needed).map(|i| card(5 + i, A, ObjectDestination::Hand, creature())));
            let game = cast_morph_with_cards(cards);
            let before = game.clone();
            let mut viewer = scope(&game, viewer_a());
            let snapshot = project_test(&mut viewer).unwrap();
            assert!(view(&game, viewer_b()).0.action_offers.is_empty());
            let offer = snapshot
                .action_offers
                .iter()
                .find(|o| matches!(o.action, PlayerAction::TurnFaceUp { .. }));
            assert_eq!(offer.is_some(), needed <= 3);
            if let Some(offer) = offer {
                let PlayerAction::TurnFaceUp {
                    selected_objects, ..
                } = &offer.action
                else {
                    unreachable!()
                };
                assert_eq!(selected_objects.len() as u64, needed);
                if needed > 0 {
                    let candidates = if exile {
                        &offer.object_cost_steps[0].candidates
                    } else {
                        &offer.object_candidates
                    };
                    assert_eq!(candidates.len(), 3);
                    for id in 2..=4 {
                        assert!(
                            candidates
                                .contains(&viewer.handle_of_object(object(&game, id)).unwrap())
                        );
                    }
                }
            }
            for mask in 0u8..8 {
                let selected_objects = (2..=4)
                    .filter(|id| mask & (1 << (id - 2)) != 0)
                    .map(|id| viewer.handle_of_object(object(&game, id)).unwrap())
                    .collect();
                let action = PlayerAction::TurnFaceUp {
                    source: viewer.handle_of_object(object(&game, 1)).unwrap(),
                    ability: 0,
                    payment: None,
                    selected_objects,
                };
                let result = viewer.propose(&command(&viewer, action));
                assert_eq!(result.is_ok(), u64::from(mask.count_ones()) == needed);
                assert_eq!(game, before);
                if let Ok(ok) = result {
                    super::super::input_codec::verify(&viewer, &ok);
                    let after = ok.into_parts().3.into_state();
                    let objects = after.execution().window().cards();
                    assert!(
                        objects
                            .get(object(&after, 1))
                            .unwrap()
                            .face_down()
                            .is_none()
                    );
                    for id in 2..=4 {
                        let moved = mask & (1 << (id - 2)) != 0;
                        let expected = match (moved, exile) {
                            (true, true) => ObjectZone::Exile,
                            (false, false) => ObjectZone::Battlefield,
                            _ => ObjectZone::Graveyard(A),
                        };
                        assert_eq!(objects.get(object(&after, id)).unwrap().zone(), expected);
                    }
                }
            }
        }
    }
}

fn pass_both(game: &GameState) -> GameState {
    let first = act(game, viewer_a(), |_| PlayerAction::Pass {});
    act(&first, viewer_b(), |_| PlayerAction::Pass {})
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn face_down_permission_excludes_spells_and_noncreatures() {
    use spellwake_engine::face_down::FaceDownKind;
    let lens = compiled_face_down_fixture(
        "Artifact",
        Some("{1}"),
        "You may look at face-down creatures you don't control any time.",
    );
    let mut game = morph_main_phase(
        vec![
            card(1, A, ObjectDestination::Hand, compiled_morph("Morph {R}")),
            card(2, B, ObjectDestination::Battlefield { controller: B }, lens),
            card(3, A, ObjectDestination::Hand, compiled_morph("Morph {R}")),
        ],
        3,
    );
    game.seed_card_face_down_on_battlefield(CardId(3), A, FaceDownKind::Forest)
        .unwrap();
    let cast = act(&game, viewer_a(), |v| PlayerAction::CastFaceDown {
        source: v.issue(NativeReference::Object(object(&game, 1))).unwrap(),
        appearance: PlayerFaceDownKind::Morph,
        payment: spend(3),
    });
    let (pending, display) = view(&cast, viewer_b());
    assert_eq!(
        pending
            .visible_objects
            .iter()
            .filter(|o| o.face_down.is_some())
            .count(),
        2
    );
    assert!(
        pending
            .visible_objects
            .iter()
            .filter(|o| o.face_down.is_some())
            .all(|o| matches!(o.identity, PlayerObjectIdentity::Concealed {}))
    );
    assert!(!display.seen.borrow().contains(&Some(CardId(1))));
    assert!(!display.seen.borrow().contains(&Some(CardId(3))));
    let (resolved, display) = view(&pass_both(&cast), viewer_b());
    let hidden = |kind| {
        resolved
            .visible_objects
            .iter()
            .find(|o| o.face_down == Some(kind))
            .unwrap()
    };
    let creature = hidden(PlayerFaceDownKind::Morph);
    assert!(matches!(
        creature.identity,
        PlayerObjectIdentity::Known { .. }
    ));
    assert!(creature.face_up_options.is_empty());
    assert!(matches!(
        hidden(PlayerFaceDownKind::Forest).identity,
        PlayerObjectIdentity::Concealed {}
    ));
    assert!(!display.seen.borrow().contains(&Some(CardId(3))));
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn face_down_permission_respects_control_and_expires() {
    use spellwake_engine::face_down::FaceDownKind;
    let ability = compiled_morph(
        "{2}: Until end of turn, you may look at face-down creatures you don't control any time.",
    );
    let mut setup = seed(vec![
        card(
            1,
            A,
            ObjectDestination::Battlefield { controller: A },
            ability,
        ),
        card(2, A, ObjectDestination::Hand, compiled_morph("Morph {R}")),
        card(3, B, ObjectDestination::Hand, compiled_morph("Morph {R}")),
    ]);
    setup.mana.push(FloatingMana {
        player: A,
        mana_type: ManaType::Colourless,
        amount: 2.into(),
    });
    let mut game = GameState::initialize_scheduled(
        GameId(90),
        context(&setup.creature_vocabulary),
        setup,
        TurnStart {
            number: 1,
            step: Step::End,
        },
    )
    .unwrap()
    .into_state();
    // Ownership alone does not permit inspection after a change of controller.
    game.seed_card_face_down_on_battlefield(CardId(2), B, FaceDownKind::Morph)
        .unwrap();
    game.seed_card_face_down_on_battlefield(CardId(3), B, FaceDownKind::Forest)
        .unwrap();
    let visible = |game: &GameState, viewer, id| {
        let (_, display) = view(game, viewer);
        display.seen.borrow().contains(&Some(CardId(id)))
    };
    assert!(!visible(&game, viewer_a(), 2));
    assert!(visible(&game, viewer_b(), 2));
    let activation = act(&game, viewer_a(), |v| {
        let snapshot = project_test(v).unwrap();
        let source = v.handle_of_object(object(&game, 1)).unwrap();
        let (ability, offer) = snapshot
            .visible_objects
            .into_iter()
            .find(|o| o.handle == source)
            .unwrap()
            .abilities
            .into_iter()
            .find_map(|a| a.activation.map(|offer| (a.handle, offer)))
            .expect("temporary viewing ability");
        assert!(offer.taps.is_empty() && offer.targets.is_none());
        PlayerAction::ActivateUntargetedAbility {
            source: offer.source,
            ability,
            payment: offer.payment,
        }
    });
    assert!(!visible(&activation, viewer_a(), 2));
    let active = pass_both(&activation);
    assert!(visible(&active, viewer_a(), 2));
    assert!(!visible(&active, viewer_a(), 3));
    let expired = pass_both(&active);
    assert_eq!(expired.turn().unwrap().position().number, 2);
    assert!(!visible(&expired, viewer_a(), 2));
    assert!(visible(&expired, viewer_b(), 2));
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn not_you_face_down_permission_includes_teammate_in_two_headed_giant() {
    use spellwake_contracts::names::NameRules;
    use spellwake_engine::{
        combat::CombatRules,
        face_down::FaceDownKind,
        setup::GameSeed,
        variants::{TableVariant, TeamId},
    };
    let seats = [SeatId(0), SeatId(1), SeatId(2), SeatId(3)];
    let roster = [
        Uuid::from_u128(201),
        Uuid::from_u128(202),
        Uuid::from_u128(203),
        Uuid::from_u128(204),
    ];
    let ability = compiled_morph(
        "{2}: Until end of turn, you may look at face-down creatures you don't control any time.",
    );
    let cards = vec![
        card(
            1,
            seats[1],
            ObjectDestination::Battlefield {
                controller: seats[1],
            },
            ability,
        ),
        card(
            2,
            seats[0],
            ObjectDestination::Hand,
            compiled_morph("Morph {R}"),
        ),
        card(
            3,
            seats[2],
            ObjectDestination::Hand,
            compiled_morph("Morph {R}"),
        ),
        card(
            4,
            seats[0],
            ObjectDestination::Hand,
            compiled_morph("Morph {R}"),
        ),
    ];
    let order = vec![CardId(1)];
    let mut setup = GameSeed::with_uniform_life(
        seats.to_vec(),
        seats[0],
        cards,
        order,
        vec![],
        30.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocabulary(),
        std::sync::Arc::new(NameRules::literal_names()),
    );
    setup.table_variant = TableVariant::TwoHeadedGiant;
    setup.seat_teams = BTreeMap::from([
        (seats[0], TeamId(0)),
        (seats[1], TeamId(0)),
        (seats[2], TeamId(1)),
        (seats[3], TeamId(1)),
    ]);
    setup.mana.push(FloatingMana {
        player: seats[1],
        mana_type: ManaType::Colourless,
        amount: 2.into(),
    });
    let mut game = GameState::initialize_scheduled(
        GameId(90510),
        context(&setup.creature_vocabulary),
        setup,
        TurnStart {
            number: 1,
            step: Step::End,
        },
    )
    .unwrap()
    .into_state();
    game.seed_card_face_down_on_battlefield(CardId(2), seats[0], FaceDownKind::Morph)
        .unwrap();
    game.seed_card_face_down_on_battlefield(CardId(3), seats[2], FaceDownKind::Morph)
        .unwrap();
    game.seed_card_face_down_on_battlefield(CardId(4), seats[0], FaceDownKind::Forest)
        .unwrap();

    fn scope_for<'a>(
        state: &'a GameState,
        seats: [SeatId; 4],
        roster: [Uuid; 4],
        idx: usize,
    ) -> NativeScope<'a> {
        let bindings = roster
            .into_iter()
            .zip(seats)
            .map(|(seat_id, native_seat)| NativeSeatBinding {
                seat_id,
                native_seat,
            })
            .collect();
        NativeScope::new(
            state,
            NativeBinding::new(context_id(), state.basis().clone(), bindings, roster[idx]).unwrap(),
        )
        .unwrap()
    }
    let visible = |state: &GameState, idx: usize, id: u64| {
        let display = Display::default();
        let _ = scope_for(state, seats, roster, idx)
            .project(&metadata(), &display)
            .unwrap();
        display.seen.borrow().contains(&Some(CardId(id)))
    };
    let pass_all = |mut state: GameState| {
        let initial_stack = state.execution().window().entries().len();
        let initial_turn = state.turn().unwrap().position().number;
        loop {
            let actors = state.execution().window().unpassed_priority_holders();
            let Some(&actor) = actors.first() else {
                break;
            };
            state = state
                .advance(GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
            if state.execution().window().entries().len() != initial_stack
                || state.turn().unwrap().position().number != initial_turn
            {
                break;
            }
        }
        state
    };

    assert!(visible(&game, 0, 2));
    assert!(!visible(&game, 0, 3));
    assert!(!visible(&game, 1, 2));
    assert!(!visible(&game, 1, 3));
    assert!(!visible(&game, 1, 4));
    assert!(visible(&game, 2, 3));
    assert!(!visible(&game, 2, 2));

    let mut mate = scope_for(&game, seats, roster, 1);
    let snapshot = project_test(&mut mate).unwrap();
    let source = mate.handle_of_object(object(&game, 1)).unwrap();
    let (ability_handle, offer) = snapshot
        .visible_objects
        .into_iter()
        .find(|o| o.handle == source)
        .unwrap()
        .abilities
        .into_iter()
        .find_map(|a| a.activation.map(|offer| (a.handle, offer)))
        .expect("temporary viewing ability");
    assert!(offer.taps.is_empty() && offer.targets.is_none());
    let original = command(
        &mate,
        PlayerAction::ActivateUntargetedAbility {
            source: offer.source,
            ability: ability_handle,
            payment: offer.payment,
        },
    );
    let proposed = mate.propose(&original).unwrap();
    super::super::input_codec::verify(&mate, &proposed);
    let activation = proposed.into_parts().3.into_state();

    assert!(!visible(&activation, 1, 2));
    assert!(!visible(&activation, 1, 3));

    let active = pass_all(activation);
    assert_eq!(active.turn().unwrap().position().number, 1);
    assert!(visible(&active, 1, 2));
    assert!(visible(&active, 1, 3));
    assert!(!visible(&active, 1, 4));
    assert!(!visible(&active, 0, 3));
    assert!(!visible(&active, 2, 2));
    assert!(!visible(&active, 3, 2));
    assert!(!visible(&active, 3, 3));

    let expired = pass_all(active);
    assert_eq!(expired.turn().unwrap().position().number, 2);
    assert!(!visible(&expired, 1, 2));
    assert!(!visible(&expired, 1, 3));
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn restricted_face_down_cast_preserves_the_staged_mana_and_conceals_the_spell() {
    use crate::native_game::NativeCastBatchError;
    // Qarsi Deceiver's mana ability on a land isolates the spending restriction.
    let producer = compiled_face_down_fixture(
        "Land",
        None,
        "{T}: Add {C}. Spend this mana only to cast a face-down creature spell, pay a mana cost to turn a manifested creature face up, or pay a morph cost.",
    );
    let game = morph_main_phase(
        vec![
            card(1, A, ObjectDestination::Hand, compiled_morph("Morph {R}")),
            card(
                2,
                A,
                ObjectDestination::Hand,
                compiled_face_down_fixture("Artifact", Some("{3}"), ""),
            ),
            card(
                3,
                A,
                ObjectDestination::Battlefield { controller: A },
                producer,
            ),
        ],
        2,
    );
    let before = game.clone();
    let mut viewer = scope(&game, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let handle = |id| viewer.handle_of_object(object(&game, id)).unwrap();
    assert!(
        snapshot
            .cast_offers
            .iter()
            .flatten()
            .all(|o| o.source != handle(2))
    );
    let offer = snapshot
        .action_offers
        .iter()
        .find(|o| matches!(&o.action, PlayerAction::CastFaceDown { source, appearance: PlayerFaceDownKind::Morph, .. } if *source == handle(1)))
        .expect("two floating mana plus the restricted tap fund morph");
    let [tap] = offer.taps.as_slice() else {
        panic!("expected one mana activation")
    };
    assert!(tap.source == handle(3));
    let batch = |action| {
        viewer.prepare_cast_batch(&[
            command(
                &viewer,
                PlayerAction::ActivateMana {
                    source: tap.source.clone(),
                    ability: tap.ability.clone(),
                },
            ),
            command(&viewer, action),
        ])
    };
    let PlayerAction::CastFaceDown {
        payment: Some(price),
        ..
    } = &offer.action
    else {
        panic!("expected a paid morph quote")
    };
    assert!(price.spend == spend(3).unwrap().spend);
    let [row] = price.restricted_mana.as_slice() else {
        panic!("expected exactly one restricted mana lot")
    };
    assert!(
        row.color == ManaColor::Colourless
            && row.amount == RulesCount::try_from("1".to_owned()).unwrap()
    );
    assert!(
        row.predicate
            .as_ref()
            .unwrap()
            .spell_clauses
            .iter()
            .any(|c| c.cast_mode == Some(PlayerSpellCastMode::FaceDown))
    );
    let mut wrong = price.clone();
    wrong.restricted_mana[0].predicate = None;
    wrong.restricted_mana[0].restriction = PlayerManaRestriction::CreatureSpell;
    for invalid in [
        PlayerAction::CastFaceDown {
            source: handle(1),
            appearance: PlayerFaceDownKind::Morph,
            payment: spend(3),
        },
        PlayerAction::CastFaceDown {
            source: handle(1),
            appearance: PlayerFaceDownKind::Morph,
            payment: Some(wrong),
        },
        PlayerAction::CastUntargeted {
            source: handle(2),
            payment: Some(price.clone()),
        },
    ] {
        assert!(
            matches!(batch(invalid), Err(NativeCastBatchError::Bridge { step: 1, cause }) if cause.native_error().is_some())
        );
        assert_eq!(game, before);
    }
    let accepted = batch(offer.action.clone()).unwrap();
    let paid = accepted.state();
    assert_eq!(paid.execution().mana(A, ManaType::Colourless), 0.into());
    assert!(
        paid.execution()
            .restricted_mana()
            .values()
            .all(|n| !n.is_positive())
    );
    let (other, display) = view(paid, viewer_b());
    assert_eq!(other.stack[0].label, "Face-down creature spell");
    let hidden = other
        .visible_objects
        .iter()
        .find(|o| o.face_down.is_some())
        .unwrap();
    assert!(matches!(
        hidden.identity,
        PlayerObjectIdentity::Concealed {}
    ));
    assert!(hidden.face_up_options.is_empty());
    assert!(!display.seen.borrow().contains(&Some(CardId(1))));
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn restricted_face_up_mana_matches_the_selected_cost() {
    use spellwake_engine::mana::{ManaRestriction, ManaSpecialAction};
    let creature = compiled_morph("Morph {R}");
    let manifest = compiled_face_down_fixture(
        "Sorcery",
        Some("{0}"),
        "Manifest the top card of your library.",
    );
    for (purpose, permission) in [
        ("pay a morph cost", ManaSpecialAction::PayMorphCost),
        (
            "pay a mana cost to turn a manifested creature face up",
            ManaSpecialAction::TurnManifestedFaceUp,
        ),
    ] {
        let producer = compiled_face_down_fixture(
            "Land",
            None,
            &format!("{{T}}: Add {{R}}. Spend this mana only to {purpose}."),
        );
        let mana_id = producer.mana[0].id;
        let game = cast_morph_with_cards(vec![
            card(1, A, ObjectDestination::Hand, creature.clone()),
            card(2, A, ObjectDestination::LibraryBottom, creature.clone()),
            card(3, A, ObjectDestination::Hand, manifest.clone()),
            card(
                4,
                A,
                ObjectDestination::Battlefield { controller: A },
                producer,
            ),
        ]);
        let cast = act(&game, viewer_a(), |v| PlayerAction::CastUntargeted {
            source: v.issue(NativeReference::Object(object(&game, 3))).unwrap(),
            payment: None,
        });
        let game = pass_both(&cast);
        let funded = act(&game, viewer_a(), |v| {
            let source = object(&game, 4);
            PlayerAction::ActivateMana {
                source: v.issue(NativeReference::Object(source)).unwrap(),
                ability: v
                    .issue(NativeReference::ManaAbility {
                        source,
                        ability: ManaAbilityRef::Printed(mana_id),
                    })
                    .unwrap(),
            }
        });
        let before = funded.clone();
        let mut viewer = scope(&funded, viewer_a());
        let snapshot = project_test(&mut viewer).unwrap();
        let seat = snapshot
            .players
            .iter()
            .find(|p| p.seat_id == viewer_a())
            .unwrap();
        assert_eq!(seat.restricted_mana.len(), 1);
        let predicate = crate::native_game::translate::translate_mana_predicate(
            seat.restricted_mana[0].predicate.as_ref().unwrap(),
            &vocabulary(),
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(predicate.special_actions, BTreeSet::from([permission]));
        let restricted = (A, ManaType::Red, ManaRestriction::Predicate(predicate));
        assert_eq!(funded.execution().restricted_mana()[&restricted], 1.into());
        assert_eq!(funded.execution().mana(A, ManaType::Red), 1.into());
        let offers = snapshot
            .action_offers
            .iter()
            .filter(|offer| matches!(offer.action, PlayerAction::TurnFaceUp { .. }))
            .collect::<Vec<_>>();
        assert_eq!(
            offers.len(),
            if permission == ManaSpecialAction::PayMorphCost {
                2
            } else {
                1
            }
        );
        // Only the manifested copy has both the morph and printed-cost options.
        for (id, ability) in [(1, 0), (2, 0), (2, 1)] {
            let allowed = (ability == 0) == (permission == ManaSpecialAction::PayMorphCost);
            let mut price = spend(0).unwrap();
            price.spend.push(ManaSpend {
                color: ManaColor::Red,
                amount: RulesCount::try_from("1".to_owned()).unwrap(),
            });
            let action = PlayerAction::TurnFaceUp {
                source: viewer.handle_of_object(object(&funded, id)).unwrap(),
                ability,
                payment: Some(price),
                selected_objects: vec![],
            };
            assert_eq!(
                offers
                    .iter()
                    .any(|offer| offer.action == action && offer.taps.is_empty()),
                allowed
            );
            let result = viewer.propose(&command(&viewer, action));
            assert_eq!(result.is_ok(), allowed);
            assert_eq!(funded, before);
            if let Ok(accepted) = result {
                super::super::input_codec::verify(&viewer, &accepted);
                let paid = accepted.into_parts().3.into_state();
                assert_eq!(paid.execution().mana(A, ManaType::Red), 0.into());
                assert!(
                    paid.execution()
                        .restricted_mana()
                        .values()
                        .all(|n| !n.is_positive())
                );
                assert!(
                    paid.execution()
                        .window()
                        .cards()
                        .get(object(&funded, id))
                        .unwrap()
                        .face_down()
                        .is_none()
                );
            }
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn restricted_morph_x_uses_only_compatible_mana_and_creates_the_paid_tokens() {
    use spellwake_engine::{
        mana::{ManaRestriction, ManaSpecialAction, ManaSpendPredicate},
        program::{EffectManaYield, ResolvingPlayer},
        toolbox::MutatePlayerSpec,
    };
    let trumpeter = compiled_morph(
        "Morph {X}{X}{R}\nWhen this creature is turned face up, create X 1/1 red Goblin creature tokens.",
    );
    let restricted = |action| {
        ManaRestriction::Predicate(ManaSpendPredicate {
            special_actions: BTreeSet::from([action]),
            ..Default::default()
        })
    };
    for (restriction, allowed) in [
        (restricted(ManaSpecialAction::TurnFaceUp), true),
        (restricted(ManaSpecialAction::TurnCreatureFaceUp), true),
        (restricted(ManaSpecialAction::PayMorphCost), true),
        (restricted(ManaSpecialAction::TurnManifestedFaceUp), false),
        (ManaRestriction::ArtifactSpell, false),
    ] {
        let producer = instant(
            BodyTarget::None,
            [
                EffectManaYield::Fixed([(ManaType::Red, 1.into())].into()),
                EffectManaYield::RestrictedFixed {
                    bundle: [(ManaType::Colourless, 2.into())].into(),
                    restriction,
                },
            ]
            .into_iter()
            .map(|output| {
                Instruction::MutatePlayer(Box::new(MutatePlayerSpec::add_mana(
                    ResolvingPlayer::Controller,
                    output,
                )))
            })
            .collect(),
        );
        let game = cast_morph(trumpeter.clone(), vec![producer]);
        let cast = act(&game, viewer_a(), |v| PlayerAction::CastUntargeted {
            source: v.issue(NativeReference::Object(object(&game, 2))).unwrap(),
            payment: None,
        });
        let funded = pass_both(&cast);
        let before = funded.clone();
        let mut viewer = scope(&funded, viewer_a());
        let snapshot = project_test(&mut viewer).unwrap();
        let source = viewer.handle_of_object(object(&funded, 1)).unwrap();
        let offers = snapshot
            .action_offers
            .iter()
            .filter_map(|o| match &o.action {
                PlayerAction::TurnFaceUp {
                    payment: Some(price),
                    ..
                } => {
                    assert!(price.restricted_mana.is_empty());
                    Some(&o.action)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(offers.len(), if allowed { 2 } else { 1 });
        for x in [0, 1] {
            let mut price = spend(x * 2).unwrap();
            price.spend.push(ManaSpend {
                color: ManaColor::Red,
                amount: RulesCount::try_from("1".to_owned()).unwrap(),
            });
            let action = PlayerAction::TurnFaceUp {
                source: source.clone(),
                ability: 0,
                payment: Some(price.clone()),
                selected_objects: vec![],
            };
            let direct = viewer.propose(&command(&viewer, action));
            assert_eq!(direct.is_ok(), allowed || x == 0);
            let offered = offers.iter().copied().find(|a| matches!(a, PlayerAction::TurnFaceUp {payment: Some(p), ..}
                if p.spend.len() == price.spend.len() && p.spend.iter().all(|row| price.spend.contains(row))));
            assert_eq!(offered.is_some(), direct.is_ok());
            assert_eq!(funded, before);
            if x == 1 && allowed {
                let paid = viewer
                    .propose(&command(&viewer, offered.unwrap().clone()))
                    .unwrap();
                super::super::input_codec::verify(&viewer, &paid);
                let flipped = paid.into_parts().3.into_state();
                assert!(
                    flipped
                        .execution()
                        .restricted_mana()
                        .values()
                        .all(|n| !n.is_positive())
                );
                for kind in ManaType::ALL {
                    assert_eq!(flipped.execution().mana(A, kind), 0.into());
                }
                let resolved = pass_both(&flipped);
                let tokens = resolved
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
                    .collect::<Vec<_>>();
                assert_eq!(tokens.len(), 1);
                assert_eq!(tokens[0].controller(), Some(A));
            }
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn sacrifice_to_turn_up_excludes_the_source_and_opposing_creatures() {
    let creature = || Program::creature(None, 1.into(), 1.into(), BTreeSet::new());
    let game = cast_morph_with_cards(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            compiled_morph("Morph—Sacrifice a creature."),
        ),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            creature(),
        ),
        card(
            3,
            B,
            ObjectDestination::Battlefield { controller: B },
            creature(),
        ),
    ]);
    let mut viewer = scope(&game, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    let offer = snapshot
        .action_offers
        .iter()
        .find(|o| o.sacrifice_to_turn_up)
        .expect("select a sacrifice");
    assert!(offer.object_candidates == vec![viewer.handle_of_object(object(&game, 2)).unwrap()]);
    for id in [1, 2, 3] {
        let mut action = offer.action.clone();
        let PlayerAction::TurnFaceUp {
            selected_objects, ..
        } = &mut action
        else {
            panic!("turn face up")
        };
        *selected_objects = vec![viewer.handle_of_object(object(&game, id)).unwrap()];
        let result = viewer.propose(&command(&viewer, action));
        assert_eq!(result.is_ok(), id == 2);
        if let Ok(accepted) = result {
            let paid = accepted.into_parts().3.into_state();
            assert_eq!(
                paid.execution()
                    .window()
                    .cards()
                    .get(object(&paid, 2))
                    .unwrap()
                    .zone(),
                ObjectZone::Graveyard(A)
            );
        }
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn compound_face_up_costs_follow_printed_order() {
    use crate::player_wire::PlayerObjectCostKind;
    let printed = compiled_morph("Morph—Reveal a black card from your hand, sacrifice a creature.");
    let mut price = ManaCost::free();
    price.required.insert(ManaType::Black, 1.into());
    let black = || Program::creature(Some(price.clone()), 1.into(), 1.into(), BTreeSet::new());
    let game = cast_morph_with_cards(vec![
        card(1, A, ObjectDestination::Hand, printed),
        card(2, A, ObjectDestination::Hand, black()),
        card(3, A, ObjectDestination::Hand, black()),
        card(
            4,
            A,
            ObjectDestination::Battlefield { controller: A },
            black(),
        ),
        card(
            5,
            A,
            ObjectDestination::Battlefield { controller: A },
            black(),
        ),
        card(
            6,
            B,
            ObjectDestination::Battlefield { controller: B },
            black(),
        ),
    ]);
    let before = game.clone();
    let mut viewer = scope(&game, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    assert!(view(&game, viewer_b()).0.action_offers.is_empty());
    let offer = snapshot
        .action_offers
        .iter()
        .find(|o| !o.object_cost_steps.is_empty())
        .unwrap();
    let [reveal, sacrifice] = offer.object_cost_steps.as_slice() else {
        panic!("two ordered steps")
    };
    let handle = |id| viewer.handle_of_object(object(&game, id)).unwrap();
    assert!(
        reveal.kind == PlayerObjectCostKind::Reveal
            && sacrifice.kind == PlayerObjectCostKind::Sacrifice
    );
    assert_eq!((reveal.count, sacrifice.count), (1, 1));
    assert_eq!(
        (reveal.candidates.len(), sacrifice.candidates.len()),
        (2, 2)
    );
    let mut accepted_actions = vec![];
    let mut rejected_actions = vec![];
    for ids in [
        vec![],
        vec![2],
        vec![2, 2],
        vec![4, 2],
        vec![3, 1],
        vec![3, 6],
        vec![2, 5, 4],
        vec![2, 4],
        vec![2, 5],
        vec![3, 4],
        vec![3, 5],
    ] {
        let mut action = offer.action.clone();
        let PlayerAction::TurnFaceUp {
            selected_objects, ..
        } = &mut action
        else {
            panic!("turn face up")
        };
        *selected_objects = ids.iter().copied().map(handle).collect();
        let result = viewer.propose(&command(&viewer, action.clone()));
        let legal = matches!(ids.as_slice(), [2 | 3, 4 | 5]);
        assert_eq!(result.is_ok(), legal);
        assert_eq!(game, before);
        if let Ok(accepted) = result {
            accepted_actions.push(action);
            super::super::input_codec::verify(&viewer, &accepted);
            let paid = accepted.into_parts().3.into_state();
            assert_eq!(
                paid.face_down_reveals()
                    .map(|(o, _)| o.id())
                    .collect::<Vec<_>>(),
                [object(&game, ids[0])]
            );
            assert_eq!(
                paid.execution()
                    .window()
                    .cards()
                    .get(object(&paid, ids[1]))
                    .unwrap()
                    .zone(),
                ObjectZone::Graveyard(A)
            );
            let (_, display) = view(&paid, viewer_b());
            assert!(!display.seen.borrow().contains(&Some(CardId(5 - ids[0]))));
        } else {
            rejected_actions.push(action);
        }
    }
    if let Some(path) = std::env::var_os("SPELLWAKE_OBJECT_COVERAGE_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "snapshot":snapshot, "accepted":accepted_actions, "rejected":rejected_actions
            }))
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn counted_morph_reveals_project_every_pair() {
    let printed = compiled_morph("Morph—Reveal two black cards from your hand.");
    let mut price = ManaCost::free();
    price.required.insert(ManaType::Black, 1.into());
    let game = cast_morph(
        printed,
        vec![Program::creature(Some(price), 1.into(), 1.into(), BTreeSet::new()); 17],
    );
    let mut viewer = scope(&game, viewer_a());
    let snapshot = project_test(&mut viewer).unwrap();
    assert!(view(&game, viewer_b()).0.action_offers.is_empty());
    assert_eq!(snapshot.action_offers.len(), 1);
    let offer = &snapshot.action_offers[0];
    assert_eq!(offer.object_candidates.len(), 17);
    let mut seen = 0;
    for (i, first) in offer.object_candidates.iter().enumerate() {
        for second in &offer.object_candidates[..=i] {
            let mut action = offer.action.clone();
            let PlayerAction::TurnFaceUp {
                selected_objects, ..
            } = &mut action
            else {
                panic!("reveal")
            };
            *selected_objects = vec![first.clone(), second.clone()];
            let accepted = viewer.propose(&command(&viewer, action));
            assert_eq!(accepted.is_ok(), first != second);
            seen += usize::from(accepted.is_ok());
        }
    }
    assert_eq!(seen, 136);
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn morph_reveal_offers_only_matching_hand_cards_and_discloses_only_the_confirmed_card() {
    let printed = compiled_morph("Morph—Reveal a black card from your hand.");
    let mut black_cost = ManaCost::free();
    black_cost.required.insert(ManaType::Black, 1.into());
    let black = Program::creature(Some(black_cost), 1.into(), 1.into(), BTreeSet::new());
    let forest = Program::land(BTreeSet::from([LandType::Forest]), vec![]);
    let game = cast_morph(printed, vec![black.clone(), black, forest]);
    let before = game.clone();
    let (other, display) = view(&game, viewer_b());
    assert!(display.seen.borrow().is_empty());
    assert!(other.action_offers.is_empty());
    assert!(
        other
            .visible_objects
            .iter()
            .all(|o| o.face_up_options.is_empty())
    );
    let permanent = object(&game, 1);
    for confirm in [false, true] {
        let mut viewer = scope(&game, viewer_a());
        let snapshot = project_test(&mut viewer).unwrap();
        let handle = |id| viewer.handle_of_object(object(&game, id)).unwrap();
        let flip = |id| PlayerAction::TurnFaceUp {
            source: handle(1),
            ability: 0,
            payment: None,
            selected_objects: vec![handle(id)],
        };
        let offers = snapshot
            .action_offers
            .iter()
            .map(|o| &o.action)
            .collect::<Vec<_>>();
        assert_eq!(offers.len(), 2);
        assert!(offers.contains(&&flip(2)) && offers.contains(&&flip(3)));
        assert!(viewer.propose(&command(&viewer, flip(4))).is_err());
        assert_eq!(game, before);
        if !confirm {
            continue;
        }
        let chosen = offers.into_iter().find(|a| **a == flip(3)).unwrap();
        let paid = viewer.propose(&command(&viewer, chosen.clone())).unwrap();
        super::super::input_codec::verify(&viewer, &paid);
        let revealed = paid.into_parts().3.into_state();
        assert_eq!(object(&revealed, 1), permanent);
        assert!(
            revealed
                .execution()
                .window()
                .cards()
                .get(permanent)
                .unwrap()
                .face_down()
                .is_none()
        );
        assert_eq!(
            revealed
                .face_down_reveals()
                .map(|(o, _)| o.id())
                .collect::<Vec<_>>(),
            [object(&game, 3)]
        );
        let (other, display) = view(&revealed, viewer_b());
        let seen = display.seen.borrow();
        assert!(seen.contains(&Some(CardId(3))));
        assert!(!seen.contains(&Some(CardId(2))) && !seen.contains(&Some(CardId(4))));
        assert_eq!(
            other
                .players
                .iter()
                .find(|p| p.seat_id == viewer_a())
                .unwrap()
                .face_down_reveals
                .len(),
            1
        );
    }
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn morph_and_foretell_disclose_only_authorized_faces_through_resolution_and_concession() {
    let mut game = setup_hidden();
    game = act(&game, viewer_a(), |v| PlayerAction::Foretell {
        source: v.issue(NativeReference::Object(object(&game, 2))).unwrap(),
        payment: spend(2),
    });
    game = act(&game, viewer_a(), |v| PlayerAction::CastFaceDown {
        source: v.issue(NativeReference::Object(object(&game, 1))).unwrap(),
        appearance: PlayerFaceDownKind::Morph,
        payment: spend(3),
    });
    let spectator = scope(&game, viewer_a())
        .project_spectator(
            Amount::from(0u64),
            &Display::default(),
            crate::native_game::projection::SpectatorHands::Revealed,
        )
        .unwrap();
    assert_eq!(spectator.visible_objects.len(), 2);
    assert!(spectator.visible_objects.iter().all(|obj| matches!(
        obj.identity,
        PlayerObjectIdentity::Concealed {}
    ) && obj.face_up_options.is_empty()));
    let (other, display) = view(&game, viewer_b());
    assert_eq!(spectator.stack[0].label, "Face-down creature spell");
    assert_eq!(other.stack[0].label, "Face-down creature spell");
    assert!(display.calls.borrow().is_empty());
    assert_eq!(other.visible_objects.len(), 2);
    for obj in &other.visible_objects {
        assert!(matches!(obj.identity, PlayerObjectIdentity::Concealed {}));
        assert!(obj.face_up_options.is_empty());
        assert!(obj.face_down_order.is_some());
        if obj.face_down.is_some() {
            let properties = obj.public_properties.as_ref().unwrap();
            assert_eq!(properties.power, Some(2.into()));
            assert!(properties.colors.is_empty());
        } else {
            assert!(obj.foretold_on_turn.is_some());
            assert!(obj.public_properties.is_none());
        }
    }
    let (controller, _) = view(&game, viewer_a());
    assert!(
        controller
            .visible_objects
            .iter()
            .all(|obj| matches!(obj.identity, PlayerObjectIdentity::Known { .. }))
    );
    game = act(&game, viewer_a(), |_| PlayerAction::Pass {});
    game = act(&game, viewer_b(), |_| PlayerAction::Pass {});
    let (controller, _) = view(&game, viewer_a());
    let face = controller
        .visible_objects
        .iter()
        .find(|o| o.face_down.is_some())
        .unwrap();
    assert_eq!(face.face_up_options.len(), 1);
    assert_eq!(face.face_up_options[0].ability, 0);
    let still_hidden = game.clone();
    game = act(&game, viewer_a(), |v| PlayerAction::TurnFaceUp {
        source: v.issue(NativeReference::Object(object(&game, 1))).unwrap(),
        ability: 0,
        payment: spend(0),
        selected_objects: Vec::new(),
    });
    let (other, display) = view(&game, viewer_b());
    assert!(display.seen.borrow().contains(&Some(CardId(1))));
    assert!(!display.seen.borrow().contains(&Some(CardId(2))));
    assert!(other.visible_objects.iter().any(|obj| {
        obj.public_properties
            .as_ref()
            .is_some_and(|props| props.power == Some(5.into()))
    }));
    let ended = act(&still_hidden, viewer_b(), |_| PlayerAction::Concede {});
    let (other, display) = view(&ended, viewer_b());
    assert!(
        display.seen.borrow().contains(&Some(CardId(1)))
            && display.seen.borrow().contains(&Some(CardId(2)))
    );
    assert_eq!(
        other
            .players
            .iter()
            .find(|p| p.seat_id == viewer_a())
            .unwrap()
            .face_down_reveals
            .len(),
        2
    );
}

#[test]
#[ignore = "requires retained vocabulary for the two-seat native projection"]
fn face_up_x_is_private_and_quotes_only_whole_multiples() {
    let mut game = setup_face_up(FaceUpAbility::VariableX {
        kind: spellwake_engine::face_down::FaceDownKind::Morph,
        mana: ManaCost::generic(0.into()),
        x_count: 2,
    });
    game = act(&game, viewer_a(), |v| PlayerAction::CastFaceDown {
        source: v.issue(NativeReference::Object(object(&game, 1))).unwrap(),
        appearance: PlayerFaceDownKind::Morph,
        payment: spend(3),
    });
    game = act(&game, viewer_a(), |_| PlayerAction::Pass {});
    game = act(&game, viewer_b(), |_| PlayerAction::Pass {});
    let (other, _) = view(&game, viewer_b());
    assert!(
        other
            .visible_objects
            .iter()
            .all(|o| o.face_up_options.is_empty())
    );
    let (controller, _) = view(&game, viewer_a());
    let face = controller
        .visible_objects
        .iter()
        .find(|o| o.face_down.is_some())
        .unwrap();
    assert_eq!(face.face_up_options[0].x_count, Some(2));
    let payments = controller
        .action_offers
        .iter()
        .filter_map(|offer| match &offer.action {
            PlayerAction::TurnFaceUp {
                source, payment, ..
            } if source == &face.handle => Some(payment.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(payments == vec![None, spend(2)]);
}
