//! Actual kernel decision frames, with exact translated input and atomic source checks.
mod damage_components;
mod team_attack;
use super::*;
use crate::player_wire::PlayerChoice;
use spellwake_engine::{
    effects::OptionalEffectChoice,
    game::{DecisionReply, RuleFrame},
    program::{AffectedPlayers, CardType, CreatureTypeSlot, PermanentTypeFilter, ResolvingPlayer},
    token::{TokenCreation, TokenDefinition, TokenName},
};

fn resolve(source: &GameState) -> GameState {
    let passed = bridged(source, viewer_a(), |_| PlayerAction::Pass {});
    bridged(&passed, viewer_b(), |_| PlayerAction::Pass {})
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn battlefield_search_projects_and_enters_in_timestamp_order() {
    use crate::player_wire::{PlayerDomain, PlayerSearchMode};
    use spellwake_content::{CatalogFace, InventoryCard};
    use spellwake_engine::{
        object_identity::ObjectZone,
        program::{ProgramKind, Supertype},
    };

    // Searching for a stated quality can fail to find. An unrestricted search
    // for three cards requires all three when enough cards are available.
    for (subject, required) in [
        ("up to three basic land cards", false),
        ("three cards", true),
    ] {
        let name = "Ordered search";
        let definition = InventoryCard {
            scryfall_id: Uuid::from_u128(1).to_string(),
            oracle_id: Some(Uuid::from_u128(2).to_string()),
            name: name.into(),
            layout: "normal".into(),
            faces: vec![CatalogFace {
                name: name.into(),
                type_line: Some("Instant".into()),
                oracle_text: Some(format!(
                    "Search your library for {subject}, put them onto the battlefield tapped, then shuffle."
                )),
                mana_cost: Some("{0}".into()),
                power: None,
                toughness: None,
                color_indicator: None,
            }],
            legalities: BTreeMap::new(),
            eligible_formats: Vec::new(),
            required_by_base_formats: true,
            program_evidence: "ordered-search-test",
        };
        let program = spellwake_card_programs::v2_lowering::compile_v2_with_reason(
            &definition,
            &vocabulary(),
        )
        .unwrap();
        let ProgramKind::Spell(spell) = program.kind else {
            panic!("expected a spell")
        };
        let mut land = Program::land(BTreeSet::from([LandType::Forest]), vec![]);
        land.supertypes.insert(Supertype::Basic);
        let pending = start(
            spell.body.into_instructions(),
            (2..=5)
                .map(|id| card(id, A, ObjectDestination::LibraryTop, land.clone()))
                .collect(),
        );
        let pending = pending
            .supply_entropy(pending.basis(), vec![1; 32])
            .unwrap()
            .into_state();
        let before = pending.clone();
        let mut view = scope(&pending, viewer_a());
        let snapshot = super::projection::project_test(&mut view).unwrap();
        let offer = &snapshot.decisions[0];
        let PlayerDomain::LibrarySearch {
            mode: PlayerSearchMode::BattlefieldTimestampOrder,
            maximum: Some(3),
            required: projected,
            eligible,
            ..
        } = &offer.domain
        else {
            panic!("expected three battlefield choices for {subject}")
        };
        assert_eq!(*projected, required);
        assert_eq!(eligible.len(), 4);
        let mut orders = vec![vec![]];
        for length in 1..=3 {
            let previous = orders.clone();
            for prefix in previous.iter().filter(|ids| ids.len() == length - 1) {
                for i in 0..4 {
                    if !prefix.contains(&i) {
                        let mut next = prefix.clone();
                        next.push(i);
                        orders.push(next);
                    }
                }
            }
        }
        assert_eq!(orders.len(), 41);
        orders.extend([vec![0, 0, 1], vec![0, 1, 2, 3]]);
        for order in orders {
            let objects = order
                .iter()
                .map(|&i: &usize| eligible[i].handle.clone())
                .collect::<Vec<_>>();
            let chosen: Vec<_> = objects.iter().map(|h| view.object(h).unwrap()).collect();
            let intent = command(
                &view,
                PlayerAction::Choose {
                    decision: offer.decision.clone(),
                    response: PlayerChoice::Objects { objects },
                },
            );
            let valid = order.len() <= 3
                && (!required || order.len() == 3)
                && order.iter().collect::<BTreeSet<_>>().len() == order.len();
            assert_eq!(
                offer
                    .validate_response(&intent, viewer_a(), &[viewer_a(), viewer_b()], &[])
                    .is_ok(),
                valid
            );
            if !valid {
                let _ = rejected_proposal(&view, &intent);
                continue;
            }
            let prepared = view.propose(&intent).unwrap();
            super::input_codec::verify(&view, &prepared);
            let done = prepared.into_parts().3.into_state();
            let timestamps: BTreeMap<_, _> = done.execution().characteristic_timestamps().collect();
            let mut entered = Vec::new();
            for id in 2..=5 {
                let original = object(&pending, id);
                let current = object(&done, id);
                let actual = done.execution().window().cards().get(current).unwrap();
                if chosen.contains(&original) {
                    assert_eq!(actual.zone(), ObjectZone::Battlefield);
                    assert_eq!(actual.tapped(), Some(true));
                    entered.push((timestamps[&current], original));
                } else {
                    assert_eq!(actual.zone(), ObjectZone::Library(A));
                }
            }
            entered.sort_by_key(|pair| pair.0);
            assert_eq!(
                entered.into_iter().map(|pair| pair.1).collect::<Vec<_>>(),
                chosen
            );
        }
        assert_eq!(pending, before);
    }
}
fn start(
    instructions: Vec<Instruction>,
    others: Vec<spellwake_engine::effects::SeedCard>,
) -> GameState {
    let mut cards = vec![card(
        1,
        A,
        ObjectDestination::Hand,
        instant(BodyTarget::None, instructions),
    )];
    cards.extend(others);
    let source = state(cards);
    let cast = bridged(&source, viewer_a(), |view| PlayerAction::CastUntargeted {
        source: view
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    resolve(&cast)
}
fn rejected_proposal(
    view: &NativeScope<'_>,
    intent: &PlayerCommand,
) -> Result<PreparedNativeInput, NativeBridgeError> {
    let source = view.source.clone();
    let size = view.references.len();
    let result = view.propose(intent);
    assert!(result.is_err());
    assert_eq!(view.source, &source);
    assert_eq!(view.references.len(), size);
    result
}
fn reply(
    source: &GameState,
    response: impl FnOnce(&mut NativeScope<'_>) -> PlayerChoice,
    expected: DecisionReply,
) -> GameState {
    let before = source.clone();
    let decision = source.pending_decision().expect("actual native decision");
    let viewer = match decision.chooser() {
        A => viewer_a(),
        B => viewer_b(),
        other => panic!("unexpected chooser {other:?}"),
    };
    let mut view = scope(source, viewer);
    let handle = view
        .issue(NativeReference::Decision(decision.id()))
        .unwrap();
    for response in [
        PlayerChoice::Number { value: 1.into() },
        PlayerChoice::Distribution {
            allocations: vec![],
        },
    ] {
        let unsupported = command(
            &view,
            PlayerAction::Choose {
                decision: handle.clone(),
                response,
            },
        );
        assert!(matches!(
            rejected_proposal(&view, &unsupported),
            Err(NativeBridgeError::Unsupported)
        ));
        assert_eq!(source, &before);
    }
    let response = response(&mut view);
    let original = command(
        &view,
        PlayerAction::Choose {
            decision: handle,
            response,
        },
    );
    super::projection::verify_view(&mut view, Some(&original));
    let prepared = view.propose(&original).unwrap_or_else(|error| {
        panic!(
            "native fixture rejection: {:?}; expected {expected:?}",
            error.native_error()
        )
    });
    let expected = GameInput {
        basis: source.basis().clone(),
        actor: decision.chooser(),
        command: GameCommand::Reply {
            decision: decision.id(),
            choice: expected,
        },
    };
    super::input_codec::verify(&view, &prepared);
    assert_eq!(prepared.native_input(), &expected);
    assert!(prepared.original() == &original);
    assert_eq!(prepared.candidate(), &source.advance(expected).unwrap());
    assert_eq!(source, &before);
    let next = prepared.into_parts().3.into_state();
    let mut fresh = scope(&next, viewer);
    for (_, reference) in &view.references {
        if matches!(
            reference,
            NativeReference::Legend(_)
                | NativeReference::Trigger(_)
                | NativeReference::TokenMember(_)
                | NativeReference::DamageApplication(_)
                | NativeReference::DamageAttempt(_)
                | NativeReference::DamageSource(_)
        ) {
            let size = fresh.references.len();
            assert!(fresh.issue(*reference).is_err());
            assert_eq!(fresh.references.len(), size);
        }
    }
    let mut old = original;
    old.basis = fresh.basis().clone();
    assert!(matches!(
        rejected_proposal(&fresh, &old),
        Err(NativeBridgeError::InvalidReference)
    ));
    next
}
fn objects(
    view: &mut NativeScope<'_>,
    ids: &[spellwake_engine::object_identity::ObjectId],
) -> Vec<PlayerHandle> {
    ids.iter()
        .map(|id| view.issue(NativeReference::Object(*id)).unwrap())
        .collect()
}
fn scheduled(
    cards: Vec<spellwake_engine::effects::SeedCard>,
    step: spellwake_engine::turn::Step,
) -> GameState {
    let seed = seed(cards);
    GameState::initialize_scheduled(
        GameId(90),
        context(&seed.creature_vocabulary),
        seed,
        spellwake_engine::turn::TurnStart { number: 3, step },
    )
    .unwrap()
    .into_state()
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn optional_and_creature_type_use_actual_chooser_options_and_exclusions() {
    let source = start(
        vec![
            Instruction::OptionalSequence {
                chooser: ResolvingPlayer::Controller,
                instructions: 1,
            },
            Instruction::AdjustLife(Box::new(spellwake_engine::toolbox::AdjustLifeSpec::gain(
                spellwake_engine::toolbox::PlayerSelector::Resolving(ResolvingPlayer::Controller),
                spellwake_engine::program::ValueExpr::literal(3),
            ))),
        ],
        vec![],
    );
    assert!(matches!(
        source.pending_decision().unwrap().frame(),
        RuleFrame::OptionalEffect(_)
    ));
    for (option, total) in [
        (OptionalEffectChoice::Take, 23),
        (OptionalEffectChoice::Decline, 20),
    ] {
        let result = reply(
            &source,
            |view| PlayerChoice::Option {
                option: view.issue(NativeReference::OptionalEffect(option)).unwrap(),
            },
            DecisionReply::OptionalEffect(option),
        );
        assert_eq!(result.execution().life_total(A), Some(&total.into()));
    }
    let vocab = vocabulary();
    let excluded = vocab.resolve_label("Human").unwrap();
    let allowed = vocab.resolve_label("Elf").unwrap();
    let foreign_vocabulary = spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
        vocab.rules_revision().to_owned(),
        *vocab.rules_sha256(),
        vec!["Elf".to_owned()],
    )
    .unwrap();
    let foreign_member = foreign_vocabulary.resolve_label("Elf").unwrap();

    let source = start(
        vec![
            Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec::choose_creature_type(
                    CreatureTypeSlot::new(0),
                    BTreeSet::from([excluded]),
                ),
            )),
            Instruction::AdjustLife(Box::new(spellwake_engine::toolbox::AdjustLifeSpec::gain(
                spellwake_engine::toolbox::PlayerSelector::Resolving(ResolvingPlayer::Controller),
                spellwake_engine::program::ValueExpr::literal(2),
            ))),
        ],
        vec![],
    );
    assert!(matches!(
        source.pending_decision().unwrap().frame(),
        RuleFrame::PromptChoice(_)
    ));
    let mut view = scope(&source, viewer_a());
    let before = view.references.len();
    assert!(view.issue(NativeReference::CreatureType(excluded)).is_err());
    assert!(
        view.issue(NativeReference::CreatureType(foreign_member))
            .is_err()
    );
    assert_eq!(view.references.len(), before);
    let mut wrong_viewer = scope(&source, viewer_b());
    assert!(
        wrong_viewer
            .issue(NativeReference::Decision(
                source.pending_decision().unwrap().id()
            ))
            .is_err()
    );
    let result = reply(
        &source,
        |view| PlayerChoice::PromptChoice {
            reply: crate::player_wire::PlayerPromptReply::Options {
                options: vec![view.issue(NativeReference::CreatureType(allowed)).unwrap()],
            },
        },
        DecisionReply::PromptChoice(spellwake_engine::toolbox::PromptChoiceReply::CreatureType(
            allowed,
        )),
    );
    assert_eq!(result.execution().life_total(A), Some(&22.into()));
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn sacrifice_selection_and_resolution_graveyard_order_keep_native_identity_and_order() {
    let source = start(
        vec![Instruction::ZoneOp(Box::new(
            spellwake_engine::toolbox::ZoneOpSpec::sacrifice(
                AffectedPlayers::One(ResolvingPlayer::Controller),
                spellwake_engine::program::ValueExpr::Literal(2.into()),
                PermanentTypeFilter {
                    any_types: Default::default(),
                    required_types: BTreeSet::from([CardType::Creature]),
                    forbidden_types: BTreeSet::new(),
                    object_filter: None,
                },
            ),
        ))],
        (2..=4)
            .map(|id| {
                card(
                    id,
                    A,
                    ObjectDestination::Battlefield { controller: A },
                    Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
                )
            })
            .collect(),
    );
    let RuleFrame::ResolutionSelect(frame) = source.pending_decision().unwrap().frame() else {
        panic!("selection frame")
    };
    assert_eq!(frame.required(), 2);
    let selected = vec![frame.domain()[2], frame.domain()[0]];
    let mut invalid = scope(&source, viewer_a());
    let handle = invalid
        .issue(NativeReference::Decision(
            source.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let too_few = objects(&mut invalid, &selected[..1]);
    let rejected = command(
        &invalid,
        PlayerAction::Choose {
            decision: handle,
            response: PlayerChoice::Objects { objects: too_few },
        },
    );
    assert!(matches!(
        rejected_proposal(&invalid, &rejected),
        Err(NativeBridgeError::Native(_))
    ));
    let ordered = reply(
        &source,
        |view| PlayerChoice::Objects {
            objects: objects(view, &selected),
        },
        DecisionReply::SelectResolution(selected.clone()),
    );
    let RuleFrame::ResolutionGraveyardOrder(frame) = ordered.pending_decision().unwrap().frame()
    else {
        panic!("resolution graveyard frame")
    };
    let order = frame.domain().iter().rev().copied().collect::<Vec<_>>();
    let result = reply(
        &ordered,
        |view| PlayerChoice::Ordering {
            ordered: objects(view, &order),
        },
        DecisionReply::OrderResolutionGraveyard(order.clone()),
    );
    assert!(result.pending_decision().is_none());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn simultaneous_token_timestamp_members_retain_reverse_order_and_reject_objects() {
    let definition = TokenDefinition::new(
        Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
        TokenName::Default {
            ordered_subtypes: vec![],
        },
        &vocabulary(),
    )
    .unwrap();
    let source = start(
        vec![Instruction::CreateTokens {
            creations: vec![
                TokenCreation::one(definition.clone()),
                TokenCreation::one(definition),
            ],
        }],
        vec![],
    );
    let RuleFrame::TimestampOrder(frame) = source.pending_decision().unwrap().frame() else {
        panic!("timestamp frame")
    };
    let members = frame
        .members()
        .iter()
        .rev()
        .map(|entry| entry.member)
        .collect::<Vec<_>>();
    assert_eq!(members.len(), 2);
    let mut wrong = scope(&source, viewer_a());
    let d = wrong
        .issue(NativeReference::Decision(
            source.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let object = wrong
        .issue(NativeReference::Object(object(&source, 1)))
        .unwrap();
    let request = command(
        &wrong,
        PlayerAction::Choose {
            decision: d,
            response: PlayerChoice::Ordering {
                ordered: vec![object],
            },
        },
    );
    assert!(matches!(
        rejected_proposal(&wrong, &request),
        Err(NativeBridgeError::WrongReferenceKind)
    ));
    let result = reply(
        &source,
        |view| PlayerChoice::Ordering {
            ordered: members
                .iter()
                .map(|member| view.issue(NativeReference::TokenMember(*member)).unwrap())
                .collect(),
        },
        DecisionReply::TimestampOrder(members.clone()),
    );
    assert!(result.pending_decision().is_none());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn legend_keep_and_check_graveyard_order_use_frozen_conflict_and_owner_domain() {
    use spellwake_contracts::names::{EnglishCardName, ObjectNames};
    use spellwake_engine::{checks::CheckDecision, program::Supertype};
    let cards = (1..=3)
        .map(|id| {
            let mut program = Program::artifact(None, vec![]);
            program.supertypes.insert(Supertype::Legendary);
            program.names =
                ObjectNames::single(EnglishCardName::new("Bridge legend fixture".into()).unwrap());
            card(
                id,
                A,
                ObjectDestination::Battlefield { controller: A },
                program,
            )
        })
        .collect();
    let source = main_state(cards);
    let RuleFrame::Checks(CheckDecision::Legend(frame)) =
        source.pending_decision().unwrap().frame()
    else {
        panic!("legend frame")
    };
    let conflict = frame.conflicts()[0].id();
    let keep = frame.conflicts()[0].domain()[1];
    let ordered = reply(
        &source,
        |view| PlayerChoice::Legend {
            conflict: view.issue(NativeReference::Legend(conflict)).unwrap(),
            keep: view.issue(NativeReference::Object(keep)).unwrap(),
        },
        DecisionReply::KeepLegend { conflict, keep },
    );
    let RuleFrame::Checks(CheckDecision::GraveyardOrder(frame)) =
        ordered.pending_decision().unwrap().frame()
    else {
        panic!("check graveyard frame")
    };
    let order = frame.domain().iter().rev().copied().collect::<Vec<_>>();
    assert_eq!(order.len(), 2);
    let result = reply(
        &ordered,
        |view| PlayerChoice::Ordering {
            ordered: objects(view, &order),
        },
        DecisionReply::OrderGraveyard(order.clone()),
    );
    assert!(result.execution().window().cards().get(keep).is_some());
    assert!(result.pending_decision().is_none());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn cleanup_discard_keeps_selection_order_without_an_extra_order_decision() {
    use spellwake_engine::{checks::CheckDecision, turn::Step};
    let source = scheduled(
        (1..=9)
            .map(|id| {
                card(
                    id,
                    A,
                    ObjectDestination::Hand,
                    Program::artifact(None, vec![]),
                )
            })
            .collect(),
        Step::Cleanup,
    );
    let RuleFrame::Checks(CheckDecision::CleanupDiscard(frame)) =
        source.pending_decision().unwrap().frame()
    else {
        panic!("cleanup frame")
    };
    assert_eq!(frame.required(), 2);
    let selected = vec![frame.domain()[1], frame.domain()[0]];
    let result = reply(
        &source,
        |view| PlayerChoice::Objects {
            objects: objects(view, &selected),
        },
        DecisionReply::Discard(selected.clone()),
    );
    assert!(result.pending_decision().is_none());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn opening_mulligan_and_bottom_preserve_order_and_reject_ordering_syntax() {
    use spellwake_engine::{
        game::OpeningSetup,
        opening::{MulliganChoice, OpeningDecision},
        shuffle::EntropyTape,
    };
    let seed = seed(
        [(A, 100), (B, 200)]
            .into_iter()
            .flat_map(|(owner, base)| {
                (0..20).map(move |n| {
                    card(
                        base + n,
                        owner,
                        ObjectDestination::LibraryBottom,
                        Program::artifact(None, vec![]),
                    )
                })
            })
            .collect(),
    );
    let mut current = GameState::initialize_opening(
        GameId(90),
        context(&seed.creature_vocabulary),
        OpeningSetup {
            seed,
            entropy: EntropyTape::new(vec![0; 1000]),
        },
    )
    .unwrap()
    .into_state();
    let mut a_mulligans = 0;
    let mut two_card_bottom_seen = false;
    for _ in 0..16 {
        let Some(decision) = current.pending_decision() else {
            break;
        };
        match decision.frame() {
            RuleFrame::Opening(OpeningDecision::Declare { .. }) => {
                let choice = if decision.chooser() == A && a_mulligans < 2 {
                    a_mulligans += 1;
                    MulliganChoice::Mulligan
                } else {
                    MulliganChoice::Keep
                };
                current = reply(
                    &current,
                    |view| PlayerChoice::Option {
                        option: view.issue(NativeReference::Mulligan(choice)).unwrap(),
                    },
                    DecisionReply::Mulligan(choice),
                );
            }
            RuleFrame::Opening(OpeningDecision::Bottom { count, hand, .. }) => {
                let selected = hand.iter().take(*count).rev().copied().collect::<Vec<_>>();
                if *count == 2 {
                    two_card_bottom_seen = true;
                    let mut view = scope(&current, viewer_a());
                    let decision = view
                        .issue(NativeReference::Decision(decision.id()))
                        .unwrap();
                    let ordered = objects(&mut view, &selected);
                    let invalid = command(
                        &view,
                        PlayerAction::Choose {
                            decision,
                            response: PlayerChoice::Ordering { ordered },
                        },
                    );
                    assert!(matches!(
                        rejected_proposal(&view, &invalid),
                        Err(NativeBridgeError::Unsupported)
                    ));
                }
                current = reply(
                    &current,
                    |view| PlayerChoice::Objects {
                        objects: objects(view, &selected),
                    },
                    DecisionReply::Bottom(selected.clone()),
                );
            }
            _ => panic!("opening frame"),
        }
    }
    assert!(two_card_bottom_seen);
    assert!(current.opening().unwrap().complete());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn copied_spell_retain_and_changed_targets_are_bound_options() {
    use spellwake_engine::effects::CopyTargetChoice;
    let source = state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_CREATURE_OR_PLAYER,
                vec![Instruction::DealDamage(Box::new(
                    spellwake_engine::toolbox::DealDamageSpec {
                        source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                        recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                        amount: spellwake_engine::program::DamageAmountSpec::Expr(
                            spellwake_engine::program::ValueExpr::literal(1),
                        ),
                        exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                    },
                ))],
            ),
        ),
        card(
            2,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::single_spell(
                    spellwake_engine::program::SpellFilter::copyable_instruction(),
                ),
                vec![Instruction::StackOp(Box::new(
                    spellwake_engine::toolbox::StackOpSpec::copy_targeted_spell(),
                ))],
            ),
        ),
    ]);
    let cast = bridged(&source, viewer_a(), |view| PlayerAction::CastTargeted {
        source: view
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        target: PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
        payment: None,
    });
    let original = cast.execution().window().entries()[0].id();
    let copied = bridged(&cast, viewer_a(), |view| PlayerAction::CastTargeted {
        source: view
            .issue(NativeReference::Object(object(&cast, 2)))
            .unwrap(),
        target: PlayerTarget::Stack {
            handle: view.issue(NativeReference::Stack(original)).unwrap(),
        },
        payment: None,
    });
    let pending = resolve(&copied);
    assert!(matches!(
        pending.pending_decision().unwrap().frame(),
        RuleFrame::CopyTargets(_)
    ));
    let mut wrong = scope(&pending, viewer_a());
    let decision = wrong
        .issue(NativeReference::Decision(
            pending.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let request = command(
        &wrong,
        PlayerAction::Choose {
            decision,
            response: PlayerChoice::Target {
                target: PlayerTarget::Seat {
                    seat_id: viewer_a(),
                },
            },
        },
    );
    assert!(matches!(
        rejected_proposal(&wrong, &request),
        Err(NativeBridgeError::Unsupported)
    ));
    for choice in [
        CopyTargetChoice::Retain,
        CopyTargetChoice::Change(TargetRef::Player(A)),
    ] {
        let result = reply(
            &pending,
            |view| PlayerChoice::Option {
                option: view.issue(NativeReference::CopyTargets(choice)).unwrap(),
            },
            DecisionReply::CopyTargets(choice),
        );
        assert_eq!(result.execution().window().spell_copies().len(), 1);
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn trigger_order_then_target_use_actual_instances_and_controller() {
    use spellwake_engine::program::{
        PlayerRelation, TriggerGrouping, TriggeredAbility, TriggeredAbilityId,
    };
    let mut watcher = Program::artifact(None, vec![]);
    watcher.triggered = (1..=2)
        .map(|id| TriggeredAbility {
            id: TriggeredAbilityId(id),
            condition: spellwake_engine::program::TriggerSpec::spell_cast(
                PlayerRelation::Controller,
                spellwake_engine::program::SpellFilter::any(),
            ),
            grouping: TriggerGrouping::EachOccurrence,
            body: if id == 1 {
                ExecutableBody::new(
                    BodyTarget::SINGLE_CREATURE_OR_PLAYER,
                    vec![Instruction::DealDamage(Box::new(
                        spellwake_engine::toolbox::DealDamageSpec {
                            source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                            recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                            amount: spellwake_engine::program::DamageAmountSpec::Expr(
                                spellwake_engine::program::ValueExpr::literal(1),
                            ),
                            exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                        },
                    ))],
                )
            } else {
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(
                        spellwake_engine::toolbox::AdjustLifeSpec::gain(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::Controller,
                            ),
                            spellwake_engine::program::ValueExpr::literal(1),
                        ),
                    ))],
                )
            },
        })
        .collect();
    let source = state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::gain(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        ),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            watcher,
        ),
    ]);
    let cast = bridged(&source, viewer_a(), |view| PlayerAction::CastUntargeted {
        source: view
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let RuleFrame::Triggers(frame) = cast.pending_decision().unwrap().frame() else {
        panic!("trigger order")
    };
    let order = frame.instances().iter().rev().copied().collect::<Vec<_>>();
    let targeting = reply(
        &cast,
        |view| PlayerChoice::Ordering {
            ordered: order
                .iter()
                .map(|id| view.issue(NativeReference::Trigger(*id)).unwrap())
                .collect(),
        },
        DecisionReply::OrderTriggers(order.clone()),
    );
    assert!(matches!(
        targeting.pending_decision().unwrap().frame(),
        RuleFrame::TriggerTarget(_)
    ));
    let result = reply(
        &targeting,
        |_| PlayerChoice::Target {
            target: PlayerTarget::Seat {
                seat_id: viewer_b(),
            },
        },
        DecisionReply::TriggerTarget(TargetRef::Player(B)),
    );
    assert!(result.pending_decision().is_none());
    assert_eq!(result.execution().window().entries().len(), 3);
}

fn pass_current(source: &GameState) -> GameState {
    use spellwake_engine::{priority::PriorityPhase, stack_window::WindowPhase};
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
        source.execution().window().phase()
    else {
        panic!("actual priority holder")
    };
    let viewer = match holder {
        A => viewer_a(),
        B => viewer_b(),
        _ => panic!("unexpected holder"),
    };
    bridged(source, viewer, |_| PlayerAction::Pass {})
}
fn count(value: i64) -> RulesCount {
    RulesCount::try_from(value.to_string()).unwrap()
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn singleton_damage_effect_order_uses_only_current_offered_application() {
    use spellwake_engine::effects::DamageDecision;
    let source =
        state(vec![
            card(
                1,
                A,
                ObjectDestination::Hand,
                instant(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::ApplyContinuous(Box::new(
                    spellwake_engine::toolbox::ApplyContinuousSpec {
                        selector: None,
                        payload:
                            spellwake_engine::toolbox::ContinuousPayload::TargetPreventionShield {
                                amount: 2.into(),
                            },
                        duration:
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        condition: None,
                        one_shot: true,
                        as_emblem: None,
                        emblem_label: None, record_chosen_player: None,
                    },
                ))],
                ),
            ),
            card(
                2,
                A,
                ObjectDestination::Hand,
                instant(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::ApplyContinuous(Box::new(
                    spellwake_engine::toolbox::ApplyContinuousSpec {
                        selector: None,
                        payload:
                            spellwake_engine::toolbox::ContinuousPayload::TargetPreventionShield {
                                amount: 4.into(),
                            },
                        duration:
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        condition: None,
                        one_shot: true,
                        as_emblem: None,
                        emblem_label: None, record_chosen_player: None,
                    },
                ))],
                ),
            ),
            card(
                3,
                A,
                ObjectDestination::Hand,
                instant(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::DealDamage(Box::new(
                        spellwake_engine::toolbox::DealDamageSpec {
                            source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                            recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                            amount: spellwake_engine::program::DamageAmountSpec::Expr(
                                spellwake_engine::program::ValueExpr::literal(3),
                            ),
                            exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                        },
                    ))],
                ),
            ),
            card(
                4,
                B,
                ObjectDestination::Battlefield { controller: B },
                Program::creature(None, 1.into(), 10.into(), BTreeSet::new()),
            ),
        ]);
    let mut current = source;
    for id in [1, 2, 3] {
        let cast = bridged(&current, viewer_a(), |view| PlayerAction::CastTargeted {
            source: view
                .issue(NativeReference::Object(object(&current, id)))
                .unwrap(),
            target: PlayerTarget::Object {
                handle: view
                    .issue(NativeReference::Object(object(&current, 4)))
                    .unwrap(),
            },
            payment: None,
        });
        current = resolve(&cast);
    }
    let RuleFrame::Damage(DamageDecision::Order(frame)) =
        current.pending_decision().unwrap().frame()
    else {
        panic!("singleton damage order")
    };
    assert_eq!(frame.applications().len(), 2);
    let application = frame.applications()[1];
    let result = reply(
        &current,
        |view| PlayerChoice::Option {
            option: view
                .issue(NativeReference::DamageApplication(application))
                .unwrap(),
        },
        DecisionReply::DamageOrder(application),
    );
    assert!(result.pending_decision().is_none());
    assert_eq!(
        result
            .execution()
            .creature(object(&result, 4))
            .unwrap()
            .unwrap()
            .damage,
        0.into()
    );
}

fn combat_fixture_program(text: &str) -> Program {
    use spellwake_content::{CatalogFace, InventoryCard};
    let name = "Attacker";
    let definition = InventoryCard {
        scryfall_id: Uuid::from_u128(1).to_string(),
        oracle_id: Some(Uuid::from_u128(2).to_string()),
        name: name.into(),
        layout: "normal".into(),
        faces: vec![CatalogFace {
            name: name.into(),
            type_line: Some("Creature — Dragon".into()),
            oracle_text: Some(text.into()),
            mana_cost: Some("{4}{W}{W}".into()),
            power: Some("5".into()),
            toughness: Some("5".into()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "combat-payment-test",
    };
    spellwake_card_programs::v2_lowering::compile_v2_with_reason(&definition, &vocabulary())
        .unwrap()
}

fn combat_offer(program: Program, opponent: Option<Program>) -> GameState {
    let battlefield = || ObjectDestination::Battlefield { controller: A };
    let forest = || Program::land(BTreeSet::from([LandType::Forest]), vec![]);
    let mut cards = vec![
        card(1, A, battlefield(), program),
        card(2, A, battlefield(), forest()),
        card(3, A, battlefield(), forest()),
        card(
            100,
            A,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ),
        card(
            200,
            B,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ),
    ];
    if let Some(opponent) = opponent {
        cards.push(card(
            4,
            B,
            ObjectDestination::Battlefield { controller: B },
            opponent,
        ));
    }
    let mut current = scheduled(cards, spellwake_engine::turn::Step::Untap);
    for _ in 0..32 {
        if current.pending_decision().is_some() {
            break;
        }
        current = pass_current(&current);
    }
    current
}

const SACRIFICE_TO_ATTACK: &str =
    "Flying, haste\nThis creature can't attack unless you sacrifice a land.";

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn collective_attack_requirement_depends_on_a_free_declaration() {
    use crate::player_wire::PlayerDomain;
    let requirement = combat_fixture_program(
        "Each opponent must attack with at least one creature each combat if able.",
    );
    for (text, mandatory) in [("Haste", true), (SACRIFICE_TO_ATTACK, false)] {
        let source = combat_offer(combat_fixture_program(text), Some(requirement.clone()));
        let mut view = scope(&source, viewer_a());
        let snapshot = super::projection::project_test(&mut view).unwrap();
        let domain = &snapshot.decisions[0].domain;
        let PlayerDomain::Attackers {
            requires_attack,
            choices,
            ..
        } = domain
        else {
            panic!("expected attack declaration")
        };
        assert_eq!(choices.len(), 1);
        assert_eq!(*requires_attack, mandatory);
        let decision = &snapshot.decisions[0];
        let skip = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Attackers {
                    assignments: vec![],
                },
            },
        );
        assert_eq!(
            decision
                .validate_response(&skip, viewer_a(), &[viewer_a(), viewer_b()], &[])
                .is_ok(),
            !mandatory
        );
        if !mandatory {
            reply(
                &source,
                |_| PlayerChoice::Attackers {
                    assignments: vec![],
                },
                DecisionReply::DeclareAttackers(vec![]),
            );
        }
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn combat_object_payments_round_trip_either_land() {
    use crate::player_wire::AttackerAssignment;
    use spellwake_engine::combat::AttackDeclaration;
    let current = combat_offer(combat_fixture_program(SACRIFICE_TO_ATTACK), None);
    let attacker = object(&current, 1);
    let staged = reply(
        &current,
        |view| PlayerChoice::Attackers {
            assignments: vec![AttackerAssignment {
                band: None,
                attacker: view.issue(NativeReference::Object(attacker)).unwrap(),
                defender: PlayerTarget::Seat {
                    seat_id: viewer_b(),
                },
            }],
        },
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker,
            defender: B,
            defending_planeswalker: None,
        }]),
    );
    for (sacrifice, keep) in [(2, 3), (3, 2)] {
        let chosen = object(&staged, sacrifice);
        let paid = reply(
            &staged,
            |view| PlayerChoice::PayAttackCost {
                selected_objects: vec![view.issue(NativeReference::Object(chosen)).unwrap()],
                life_symbols: count(0),
                payment: serde_json::from_value(serde_json::json!({"spend":[]})).unwrap(),
            },
            DecisionReply::PayAttackCost {
                selected_objects: vec![chosen],
                life_symbols: 0.into(),
                mana: Default::default(),
            },
        );
        assert_ne!(object(&paid, sacrifice), chosen);
        assert_eq!(object(&paid, keep), object(&staged, keep));
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified vocabulary; native adapter composition, not card qualification"]
fn combat_declarations_damage_order_and_prevention_use_actual_simultaneous_frames() {
    use crate::player_wire::{
        AttackerAssignment, BlockerAssignment, CombatAllocation, PreventionAllocation,
    };
    use spellwake_engine::{
        combat::{AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision},
        damage::{DamageAllocation, DamageRecipient},
        effects::DamageDecision,
        turn::Step,
    };
    let mut cards = vec![];
    for (id, owner, power, toughness) in
        [(1, A, 4, 10), (2, A, 1, 10), (3, B, 2, 10), (4, B, 2, 10)]
    {
        cards.push(card(
            id,
            owner,
            ObjectDestination::Battlefield { controller: owner },
            Program::creature(None, power.into(), toughness.into(), BTreeSet::new()),
        ));
    }
    {
        let (id, amount) = (50, 3);
        cards.push(card(
            id,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_CREATURE,
                vec![Instruction::ApplyContinuous(Box::new(
                    spellwake_engine::toolbox::ApplyContinuousSpec {
                        selector: None,
                        payload:
                            spellwake_engine::toolbox::ContinuousPayload::TargetPreventionShield {
                                amount: amount.into(),
                            },
                        duration:
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        condition: None,
                        one_shot: true,
                        as_emblem: None,
                        emblem_label: None,
                        record_chosen_player: None,
                    },
                ))],
            ),
        ));
    }
    cards.push(card(
        99,
        A,
        ObjectDestination::Battlefield { controller: A },
        Program::artifact(None, vec![]),
    ));
    for (id, owner) in [(100, A), (200, B)] {
        cards.push(card(
            id,
            owner,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ));
    }
    let mut current = scheduled(cards, Step::Untap);
    {
        let id = 50;
        let cast = bridged(&current, viewer_a(), |view| PlayerAction::CastTargeted {
            source: view
                .issue(NativeReference::Object(object(&current, id)))
                .unwrap(),
            target: PlayerTarget::Object {
                handle: view
                    .issue(NativeReference::Object(object(&current, 1)))
                    .unwrap(),
            },
            payment: None,
        });
        current = resolve(&cast);
    }
    for _ in 0..32 {
        if current.pending_decision().is_some() {
            break;
        }
        current = pass_current(&current);
    }
    assert!(matches!(
        current.pending_decision().unwrap().frame(),
        RuleFrame::Combat(CombatDecision::Attackers(_))
    ));
    let attackers = [object(&current, 1), object(&current, 2)];
    let mut wrong = scope(&current, viewer_a());
    let decision = wrong
        .issue(NativeReference::Decision(
            current.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let attacker = wrong.issue(NativeReference::Object(attackers[0])).unwrap();
    let invalid = command(
        &wrong,
        PlayerAction::Choose {
            decision,
            response: PlayerChoice::Attackers {
                assignments: vec![AttackerAssignment {
                    band: None,
                    attacker: attacker.clone(),
                    defender: PlayerTarget::Object { handle: attacker },
                }],
            },
        },
    );
    assert!(matches!(
        rejected_proposal(&wrong, &invalid),
        Err(NativeBridgeError::Unsupported)
    ));

    current = reply(
        &current,
        |view| PlayerChoice::Attackers {
            assignments: attackers
                .iter()
                .map(|id| AttackerAssignment {
                    band: None,
                    attacker: view.issue(NativeReference::Object(*id)).unwrap(),
                    defender: PlayerTarget::Seat {
                        seat_id: viewer_b(),
                    },
                })
                .collect(),
        },
        DecisionReply::DeclareAttackers(
            attackers
                .iter()
                .map(|id| AttackDeclaration {
                    attacker: *id,
                    defender: B,
                    defending_planeswalker: None,
                })
                .collect(),
        ),
    );
    current = pass_current(&pass_current(&current));
    assert!(matches!(
        current.pending_decision().unwrap().frame(),
        RuleFrame::Combat(CombatDecision::Blockers(_))
    ));
    let blockers = [object(&current, 3), object(&current, 4)];
    let mut multi = scope(&current, viewer_b());
    let decision = multi
        .issue(NativeReference::Decision(
            current.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let blocker = multi.issue(NativeReference::Object(blockers[0])).unwrap();
    let reverse = vec![
        multi.issue(NativeReference::Object(attackers[1])).unwrap(),
        multi.issue(NativeReference::Object(attackers[0])).unwrap(),
    ];
    let action = PlayerAction::Choose {
        decision,
        response: PlayerChoice::Blockers {
            assignments: vec![BlockerAssignment {
                blocker,
                attackers: reverse,
            }],
        },
    };
    let translated = multi.translate_action(&action).unwrap();
    assert!(
        matches!(translated, GameCommand::Reply { choice: DecisionReply::DeclareBlockers(ref values), .. } if values == &vec![BlockDeclaration { blocker: blockers[0], attacker: attackers[1] }, BlockDeclaration { blocker: blockers[0], attacker: attackers[0] }])
    );
    assert!(matches!(
        multi.propose(&command(&multi, action)),
        Err(NativeBridgeError::Native(_))
    ));

    current = reply(
        &current,
        |view| PlayerChoice::Blockers {
            assignments: blockers
                .iter()
                .map(|id| BlockerAssignment {
                    blocker: view.issue(NativeReference::Object(*id)).unwrap(),
                    attackers: vec![view.issue(NativeReference::Object(attackers[0])).unwrap()],
                })
                .collect(),
        },
        DecisionReply::DeclareBlockers(
            blockers
                .iter()
                .map(|id| BlockDeclaration {
                    blocker: *id,
                    attacker: attackers[0],
                })
                .collect(),
        ),
    );
    current = pass_current(&pass_current(&current));
    let RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) =
        current.pending_decision().unwrap().frame()
    else {
        panic!("combat damage assignment")
    };
    assert_eq!(frame.domains().len(), 2);
    let mut wrong = scope(&current, viewer_a());
    let decision = wrong
        .issue(NativeReference::Decision(
            current.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let source_handle = wrong.issue(NativeReference::Object(attackers[0])).unwrap();
    let invalid = command(
        &wrong,
        PlayerAction::Choose {
            decision,
            response: PlayerChoice::CombatDamage {
                assignments: vec![CombatAllocation {
                    source: source_handle.clone(),
                    target: PlayerTarget::Stack {
                        handle: source_handle,
                    },
                    amount: count(4),
                }],
            },
        },
    );
    assert!(matches!(
        rejected_proposal(&wrong, &invalid),
        Err(NativeBridgeError::Unsupported)
    ));

    let mut wrong = scope(&current, viewer_a());
    let decision = wrong
        .issue(NativeReference::Decision(
            current.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let source_handle = wrong.issue(NativeReference::Object(attackers[0])).unwrap();
    let artifact = wrong
        .issue(NativeReference::Object(object(&current, 99)))
        .unwrap();
    let invalid = command(
        &wrong,
        PlayerAction::Choose {
            decision,
            response: PlayerChoice::CombatDamage {
                assignments: vec![CombatAllocation {
                    source: source_handle,
                    target: PlayerTarget::Object { handle: artifact },
                    amount: count(4),
                }],
            },
        },
    );
    assert!(matches!(
        rejected_proposal(&wrong, &invalid),
        Err(NativeBridgeError::Unsupported)
    ));
    let assignments = vec![
        CombatDamageAssignment {
            source: attackers[0],
            target: DamageRecipient::Creature(blockers[0]),
            amount: 2.into(),
        },
        CombatDamageAssignment {
            source: attackers[0],
            target: DamageRecipient::Creature(blockers[1]),
            amount: 2.into(),
        },
        CombatDamageAssignment {
            source: attackers[1],
            target: DamageRecipient::Player(B),
            amount: 1.into(),
        },
    ];
    current = reply(
        &current,
        |view| PlayerChoice::CombatDamage {
            assignments: assignments
                .iter()
                .map(|entry| CombatAllocation {
                    source: view.issue(NativeReference::Object(entry.source)).unwrap(),
                    target: match entry.target {
                        DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id) => PlayerTarget::Object {
                            handle: view.issue(NativeReference::Object(id)).unwrap(),
                        },
                        DamageRecipient::Player(B) => PlayerTarget::Seat {
                            seat_id: viewer_b(),
                        },
                        _ => panic!("fixture target"),
                    },
                    amount: RulesCount::try_from(String::from(entry.amount.clone())).unwrap(),
                })
                .collect(),
        },
        DecisionReply::AssignCombatDamage(assignments.clone()),
    );
    let RuleFrame::Damage(DamageDecision::Allocation(frame)) =
        current.pending_decision().unwrap().frame()
    else {
        panic!("prevention allocation")
    };
    assert_eq!(frame.required(), &3.into());
    assert_eq!(frame.eligible().len(), 2);
    let allocations = vec![
        DamageAllocation {
            attempt: frame.eligible()[1].attempt(),
            amount: 2.into(),
        },
        DamageAllocation {
            attempt: frame.eligible()[0].attempt(),
            amount: 1.into(),
        },
    ];
    current = reply(
        &current,
        |view| PlayerChoice::Prevention {
            allocations: allocations
                .iter()
                .map(|entry| PreventionAllocation {
                    attempt: view
                        .issue(NativeReference::DamageAttempt(entry.attempt))
                        .unwrap(),
                    amount: if entry.amount == 2.into() {
                        count(2)
                    } else {
                        count(1)
                    },
                })
                .collect(),
        },
        DecisionReply::AllocatePrevention(allocations.clone()),
    );
    assert!(current.pending_decision().is_none());
    assert_eq!(current.execution().life_total(B), Some(&19.into()));
    assert_eq!(
        current
            .execution()
            .creature(attackers[0])
            .unwrap()
            .unwrap()
            .damage,
        1.into()
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn storm_controller_selects_each_copy_target_through_player_actions() {
    use spellwake_engine::{
        effects::CopyTargetChoice,
        program::{CastCopyKeyword, TriggeredAbility, TriggeredAbilityId},
    };
    let mut storm = instant(
        BodyTarget::SINGLE_PLAYER,
        vec![Instruction::AdjustLife(Box::new(
            spellwake_engine::toolbox::AdjustLifeSpec::lose(
                spellwake_engine::toolbox::PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                spellwake_engine::program::ValueExpr::literal(2),
            ),
        ))],
    );
    storm.triggered.push(TriggeredAbility::spell_copies(
        TriggeredAbilityId(31),
        CastCopyKeyword::Storm,
    ));
    let source = state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::gain(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        ),
        card(2, A, ObjectDestination::Hand, storm),
    ]);
    let first = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let first = resolve(&first);
    let cast = bridged(&first, viewer_a(), |v| PlayerAction::CastTargeted {
        source: v.issue(NativeReference::Object(object(&first, 2))).unwrap(),
        target: PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
        payment: None,
    });
    let pending = resolve(&cast);
    assert_eq!(pending.pending_decision().unwrap().chooser(), A);
    for choice in [
        CopyTargetChoice::Retain,
        CopyTargetChoice::Change(TargetRef::Player(A)),
    ] {
        let copied = reply(
            &pending,
            |v| PlayerChoice::Option {
                option: v.issue(NativeReference::CopyTargets(choice)).unwrap(),
            },
            DecisionReply::CopyTargets(choice),
        );
        assert_eq!(copied.execution().window().spell_copies().len(), 1);
        let done = resolve(&resolve(&copied));
        let remaining = if choice == CopyTargetChoice::Retain {
            16
        } else {
            18
        };
        assert_eq!(done.execution().life_total(B), Some(&remaining.into()));
        assert_eq!(
            done.execution().cast_turn_history().unwrap().spells,
            2.into()
        );
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn shockland_entry_pay_life_projects_and_translates_accept_and_decline() {
    use crate::player_wire::{DecisionKind, PlayerDomain};
    use spellwake_engine::{land::EntryTap, program::PermanentDefinition};

    let mut shock = Program::land(BTreeSet::from([LandType::Forest, LandType::Island]), vec![]);
    if let spellwake_engine::program::ProgramKind::Permanent(PermanentDefinition {
        entry_tap,
        ..
    }) = &mut shock.kind
    {
        *entry_tap = Some(EntryTap::UnlessPayLife(2));
    }
    let source = main_state(vec![card(1, A, ObjectDestination::Hand, shock)]);
    let played = bridged(&source, viewer_a(), |view| PlayerAction::PlayLand {
        source: view
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
    });
    assert!(matches!(
        played.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::EntryChoice(_))
    ));
    let mut view = scope(&played, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    assert_eq!(snap.decisions.len(), 1);
    assert_eq!(snap.decisions[0].kind, DecisionKind::OptionalEffect);
    let PlayerDomain::Options { options, .. } = &snap.decisions[0].domain else {
        panic!("expected Options domain for Shockland entry");
    };
    assert_eq!(options.len(), 2);
    assert!(options[0].label.contains("Pay 2 life"));

    // Accept: enters untapped and loses 2 life.
    let paid = reply(
        &played,
        |v| PlayerChoice::Option {
            option: v.issue(NativeReference::EntryPayLife(true)).unwrap(),
        },
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::PayLife(true)),
    );
    assert_eq!(paid.execution().life_total(A), Some(&18.into()));
    let land_id = object(&paid, 1);
    assert_eq!(
        paid.execution()
            .window()
            .cards()
            .get(land_id)
            .unwrap()
            .tapped(),
        Some(false)
    );

    // Decline: enters tapped and keeps 20 life.
    let declined = reply(
        &played,
        |v| PlayerChoice::Option {
            option: v.issue(NativeReference::EntryPayLife(false)).unwrap(),
        },
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::PayLife(false)),
    );
    assert_eq!(declined.execution().life_total(A), Some(&20.into()));
    let land_id = object(&declined, 1);
    assert_eq!(
        declined
            .execution()
            .window()
            .cards()
            .get(land_id)
            .unwrap()
            .tapped(),
        Some(true)
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn option_index_choice_bundle_projects_human_labels_and_translates_round_trip() {
    use crate::player_wire::{DecisionKind, PlayerDomain};
    use spellwake_engine::program::EffectManaYield;

    let mut ww = BTreeMap::new();
    ww.insert(ManaType::White, 2.into());
    let mut bb = BTreeMap::new();
    bb.insert(ManaType::Black, 2.into());
    let spell = instant(
        BodyTarget::None,
        vec![Instruction::MutatePlayer(Box::new(
            spellwake_engine::toolbox::MutatePlayerSpec::add_mana(
                spellwake_engine::program::ResolvingPlayer::Controller,
                EffectManaYield::ChoiceBundle {
                    options: vec![ww, bb],
                },
            ),
        ))],
    );
    let source = main_state(vec![card(1, A, ObjectDestination::Hand, spell)]);
    let cast = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let pending = resolve(&cast);
    let mut view = scope(&pending, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    assert_eq!(snap.decisions.len(), 1);
    assert_eq!(snap.decisions[0].kind, DecisionKind::Modes);
    let PlayerDomain::Options { options, .. } = &snap.decisions[0].domain else {
        panic!("expected Options domain for OptionIndex");
    };
    assert_eq!(options.len(), 2);
    assert_eq!(options[0].label, "Add {W}{W}");
    assert_eq!(options[1].label, "Add {B}{B}");

    let done = reply(
        &pending,
        |v| PlayerChoice::Option {
            option: v.issue(NativeReference::OptionIndex(1)).unwrap(),
        },
        DecisionReply::OptionIndex(1),
    );
    assert_eq!(
        done.execution().unrestricted_mana(A, ManaType::Black),
        2.into()
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn independent_kickers_quote_both_only_when_the_combined_payment_is_legal() {
    use spellwake_engine::program::AdditionalCastCost;
    for lands in [1_u64, 2] {
        let mut spell =
            Program::creature(Some(ManaCost::free()), 1.into(), 1.into(), BTreeSet::new());
        spell.additional_cast_costs = vec![
            AdditionalCastCost::Kicker(ManaCost::generic(1.into())),
            AdditionalCastCost::Kicker(ManaCost::generic(1.into())),
        ];
        let mut cards = vec![card(1, A, ObjectDestination::Hand, spell)];
        cards.extend((0..lands).map(|i| {
            card(
                i + 2,
                A,
                ObjectDestination::Battlefield { controller: A },
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            )
        }));
        let source = main_state(cards);
        let mut view = scope(&source, viewer_a());
        let snap = super::projection::project_test(&mut view).unwrap();
        let offers = snap.cast_offers.as_ref().unwrap();
        let options = offers[0].kicker_options.as_ref().unwrap();
        let singles = options
            .iter()
            .filter(|k| k.second_index.is_none())
            .collect::<Vec<_>>();
        assert_eq!(singles.len(), 2);
        assert!(singles.iter().all(|k| k.taps.len() == 1 && k.times == 1));
        let combined = options.iter().find(|k| k.second_index.is_some());
        if lands == 1 {
            assert!(combined.is_none());
        } else {
            let both = combined.unwrap();
            assert_eq!((both.index, both.second_index, both.times), (0, Some(1), 1));
            assert_eq!(both.cost, "{2}");
            assert_eq!(both.taps.len(), 2);
            assert!(both.taps[0].source != both.taps[1].source);
        }
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn crew_and_saddle_project_only_eligible_power_and_accept_the_combined_cost() {
    use spellwake_engine::activated::PowerAbility;
    for kind in [PowerAbility::Crew, PowerAbility::Saddle] {
        let source = main_state(vec![
            card(
                1,
                A,
                ObjectDestination::Battlefield { controller: A },
                Program::artifact(
                    None,
                    vec![ActivatedAbility::tap_for_power(
                        ActivatedAbilityId(1),
                        kind,
                        4,
                    )],
                ),
            ),
            card(
                2,
                A,
                ObjectDestination::Battlefield { controller: A },
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
            ),
            card(
                3,
                A,
                ObjectDestination::Battlefield { controller: A },
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
            ),
            card(
                4,
                B,
                ObjectDestination::Battlefield { controller: B },
                Program::creature(None, 6.into(), 6.into(), BTreeSet::new()),
            ),
        ]);
        let mut view = scope(&source, viewer_a());
        let snapshot = super::projection::project_test(&mut view).unwrap();
        let (object, ability, cost) = snapshot
            .visible_objects
            .iter()
            .find_map(|object| {
                object.abilities.iter().find_map(|ability| {
                    ability
                        .power_cost
                        .as_ref()
                        .map(|cost| (object, ability, cost))
                })
            })
            .unwrap();
        assert_eq!(ability.can_activate, Some(true));
        assert_eq!(*cost.minimum.as_rules_integer(), 4.into());
        assert_eq!(cost.contributors.len(), 2);
        assert!(
            cost.contributors
                .iter()
                .all(|row| row.power == Some(2.into()) && row.alternative.is_none())
        );
        // An explicit counter payment must never silently become a tap.
        let invalid = command(
            &view,
            PlayerAction::ActivateWithCreatures {
                use_counter: true,
                source: object.handle.clone(),
                ability: ability.handle.clone(),
                creatures: vec![cost.contributors[0].source.clone()],
            },
        );
        let _ = rejected_proposal(&view, &invalid);
        let action = PlayerAction::ActivateWithCreatures {
            use_counter: false,
            source: object.handle.clone(),
            ability: ability.handle.clone(),
            creatures: cost
                .contributors
                .iter()
                .map(|row| row.source.clone())
                .collect(),
        };
        let original = command(&view, action);
        let after = view.propose(&original).unwrap().into_parts().3.into_state();
        assert!(!after.execution().window().entries().is_empty());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn projected_rad_acorn_custom_and_hatchling_counters_follow_their_subjects() {
    use spellwake_engine::{
        effects::{CounterKind, CustomCounterKey},
        program::ValueExpr,
        toolbox::{
            CounterOp, MutateObjectSpec, MutatePlayerSpec, ObjectMutation, ObjectQuery,
            PlayerSelector,
        },
    };

    let ticket = CounterKind::Custom(CustomCounterKey::from_label("ticket").unwrap());
    let mut effects = [(CounterKind::Rad, 2), (CounterKind::Acorn, 3), (ticket, 4)]
        .into_iter()
        .map(|(kind, n)| {
            Instruction::MutatePlayer(Box::new(MutatePlayerSpec::add_counter(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                kind,
                ValueExpr::literal(n),
            )))
        })
        .collect::<Vec<_>>();
    effects.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
        ObjectQuery::Targets,
        ObjectMutation::Counters(CounterOp::Add {
            kind: CounterKind::Hatchling,
            amount: ValueExpr::literal(5),
        }),
    ))));
    let source = main_state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(BodyTarget::SINGLE_CREATURE, effects),
        ),
        card(
            2,
            B,
            ObjectDestination::Battlefield { controller: B },
            Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        ),
    ]);
    let cast = bridged(&source, viewer_a(), |view| PlayerAction::CastTargeted {
        source: view
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        target: PlayerTarget::Object {
            handle: view
                .issue(NativeReference::Object(object(&source, 2)))
                .unwrap(),
        },
        payment: None,
    });
    let done = resolve(&cast);
    for viewer in [viewer_a(), viewer_b()] {
        let mut view = scope(&done, viewer);
        let snap = super::projection::project_test(&mut view).unwrap();
        let caster = snap
            .players
            .iter()
            .find(|s| s.seat_id == viewer_a())
            .unwrap();
        assert_eq!(caster.counters.len(), 3);
        for (name, n) in [("rad", 2), ("acorn", 3), ("ticket", 4)] {
            assert!(
                caster
                    .counters
                    .iter()
                    .any(|row| row.name == name && *row.count.as_rules_integer() == n.into())
            );
        }
        assert!(
            snap.players
                .iter()
                .find(|s| s.seat_id == viewer_b())
                .unwrap()
                .counters
                .is_empty()
        );
        let counters = snap
            .visible_objects
            .iter()
            .flat_map(|o| &o.counters)
            .collect::<Vec<_>>();
        assert_eq!(counters.len(), 1);
        assert_eq!(counters[0].name, "hatchling");
        assert_eq!(*counters[0].count.as_rules_integer(), 5.into());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn energy_counter_myriad_keyword_and_extended_counter_kinds_project_cleanly() {
    use crate::player_wire::{PlayerCounterKind, PlayerKeyword};
    use spellwake_engine::{
        effects::CounterKind,
        program::{
            AttackTriggerMode, TriggerEvent, TriggerGrouping, TriggerSpec, TriggeredAbility,
            TriggeredAbilityId,
        },
    };

    // Extended PlayerCounterKind covers modern counter kinds without collapsing or failing.
    for kind in [
        CounterKind::Stun,
        CounterKind::Shield,
        CounterKind::Oil,
        CounterKind::Finality,
        CounterKind::Lore,
        CounterKind::Defense,
        CounterKind::Flying,
        CounterKind::Indestructible,
    ] {
        let wire = PlayerCounterKind::try_from(kind).expect("extended wire counter kind");
        let roundtrip: CounterKind = wire.into();
        assert_eq!(roundtrip, kind);
    }

    // Energy counters appear on PlayerSeatView.counters and Myriad projects as Myriad (not Annihilator).
    let mut myriad_creature = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    myriad_creature.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::new(TriggerEvent::Attacks {
            subject: spellwake_engine::program::ObjectFilter::self_object(),
            mode: AttackTriggerMode::Individual {
                capture_defender: true,
            },
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(
                spellwake_engine::toolbox::MutateObjectSpec::myriad(),
            ))],
        ),
    });
    let energy_spell = instant(
        BodyTarget::None,
        vec![Instruction::MutatePlayer(Box::new(
            spellwake_engine::toolbox::MutatePlayerSpec::add_counter(
                spellwake_engine::toolbox::PlayerSelector::Group(AffectedPlayers::One(
                    ResolvingPlayer::Controller,
                )),
                CounterKind::Energy,
                spellwake_engine::program::ValueExpr::Literal(3.into()),
            ),
        ))],
    );
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, energy_spell),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            myriad_creature,
        ),
    ]);
    let cast = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let done = resolve(&cast);
    let mut view = scope(&done, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    let seat_a = snap
        .players
        .iter()
        .find(|s| s.seat_id == viewer_a())
        .unwrap();
    assert!(
        seat_a
            .counters
            .iter()
            .any(|c| c.name == "energy" && *c.count.as_rules_integer() == 3.into()),
        "expected energy counter of 3 in seat view"
    );
    let bf_obj = snap
        .visible_objects
        .iter()
        .find(|o| {
            snap.zones.iter().any(|zone| {
                zone.handle() == &o.zone
                    && zone.zone_type() == crate::player_wire::PlayerZoneKind::Battlefield
            })
        })
        .unwrap();
    let props = bf_obj.public_properties.as_ref().unwrap();
    assert!(
        props.keywords.contains(&PlayerKeyword::Myriad),
        "expected Myriad keyword in public properties"
    );
    assert!(
        !props.keywords.contains(&PlayerKeyword::Annihilator),
        "Myriad must not project as Annihilator"
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn predicate_restricted_mana_projects_enforces_atomically_and_round_trips_wire() {
    use crate::player_wire::{
        ManaColor, ManaSpend, PlayerManaRestriction, PlayerPayment, PlayerRestrictedManaSpend,
        RulesCount,
    };
    use spellwake_engine::{
        mana::{ManaRestriction, ManaSpendPredicate, SpellManaClause},
        object_identity::ObjectZone,
        program::{EffectManaYield, Supertype},
    };

    let rc = |n: &str| RulesCount::try_from(n.to_owned()).unwrap();

    // 1. Jegantha-style disallow_generic predicate + Legendary-only predicate.
    let mut no_generic_pred = ManaSpendPredicate {
        allow_any_spell: true,
        disallow_generic: true,
        ..Default::default()
    };
    no_generic_pred.canonicalize();
    let no_generic_rule = ManaRestriction::Predicate(no_generic_pred);

    let mut legendary_pred = ManaSpendPredicate {
        spell_clauses: vec![SpellManaClause {
            supertype: Some(Supertype::Legendary),
            ..Default::default()
        }],
        makes_spell_uncounterable: true,
        ..Default::default()
    };
    legendary_pred.canonicalize();
    let legendary_rule = ManaRestriction::Predicate(legendary_pred);

    let producer = instant(
        BodyTarget::None,
        vec![
            Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec::add_mana(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                    EffectManaYield::RestrictedFixed {
                        bundle: [(ManaType::Red, 2.into())].into(),
                        restriction: no_generic_rule,
                    },
                ),
            )),
            Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec::add_mana(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                    EffectManaYield::RestrictedFixed {
                        bundle: [(ManaType::Green, 1.into())].into(),
                        restriction: legendary_rule,
                    },
                ),
            )),
        ],
    );
    // Costs {1}{R}: cannot be paid with 2 no-generic {R} because generic {1} cannot use disallow_generic mana.
    let mut generic_red_cost = ManaCost::free();
    generic_red_cost.generic = 1.into();
    generic_red_cost.required.insert(ManaType::Red, 1.into());
    let mut nonlegendary_creature =
        Program::creature(Some(generic_red_cost), 2.into(), 2.into(), BTreeSet::new());
    nonlegendary_creature.card_types.insert(CardType::Creature);

    // Legendary creature costing {G}: payable by legendary_rule {G}.
    let mut green_cost = ManaCost::free();
    green_cost.required.insert(ManaType::Green, 1.into());
    let mut legendary_creature =
        Program::creature(Some(green_cost), 2.into(), 2.into(), BTreeSet::new());
    legendary_creature.supertypes.insert(Supertype::Legendary);

    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, producer),
        card(2, A, ObjectDestination::Hand, nonlegendary_creature),
        card(3, A, ObjectDestination::Hand, legendary_creature),
    ]);
    let cast_prod = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let funded = resolve(&cast_prod);

    // Verify wire projection includes both predicate restricted mana entries.
    let mut view = scope(&funded, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    let seat_a = snap
        .players
        .iter()
        .find(|s| s.seat_id == viewer_a())
        .unwrap();
    assert_eq!(seat_a.restricted_mana.len(), 2);
    let red_wire = seat_a
        .restricted_mana
        .iter()
        .find(|r| r.color == ManaColor::Red)
        .expect("red predicate mana");
    assert!(red_wire.restriction == PlayerManaRestriction::Predicate);
    assert!(red_wire.predicate.as_ref().unwrap().disallow_generic);
    let green_wire = seat_a
        .restricted_mana
        .iter()
        .find(|r| r.color == ManaColor::Green)
        .expect("green predicate mana");
    assert!(green_wire.restriction == PlayerManaRestriction::Predicate);
    assert!(
        green_wire
            .predicate
            .as_ref()
            .unwrap()
            .makes_spell_uncounterable
    );

    let offers = snap.cast_offers.as_ref().expect("live cast offers");
    let red = view.handle_of_object(object(&funded, 2)).unwrap();
    let green = view.handle_of_object(object(&funded, 3)).unwrap();
    assert!(!offers.iter().any(|o| o.source == red));
    let quoted = offers
        .iter()
        .find(|o| o.source == green)
        .expect("eligible legendary spell");
    assert!(
        quoted
            .payment
            .as_ref()
            .is_some_and(|p| p.restricted_mana == [green_wire.clone()])
    );

    // Atomic rejection: trying to spend 2 no-generic {R} on {1}{R} must fail without mutating state.
    let bad_payment = PlayerPayment {
        from_lots: BTreeMap::new(),
        graveyard_permission: None,
        use_granted_flashback: false,
        exile_cast_type: None,
        alternative_cost_source: None,
        spend: vec![ManaSpend {
            color: ManaColor::Red,
            amount: rc("2"),
        }],
        restricted_mana: vec![PlayerRestrictedManaSpend {
            spell_number: None,
            source_watermark: None,
            additional_restriction: None,
            color: ManaColor::Red,
            restriction: PlayerManaRestriction::Predicate,
            creature_type: None,
            min_mana_value: None,
            predicate: red_wire.predicate.clone(),
            amount: rc("2"),
        }],
    };
    let mut bad_view = scope(&funded, viewer_a());
    let bad_handle = bad_view
        .issue(NativeReference::Object(object(&funded, 2)))
        .unwrap();
    let bad_intent = command(
        &bad_view,
        PlayerAction::CastUntargeted {
            source: bad_handle.clone(),
            payment: Some(bad_payment),
        },
    );
    let _ = rejected_proposal(&bad_view, &bad_intent);

    // Atomic rejection on malformed empty wire predicate.
    let malformed = command(
        &bad_view,
        PlayerAction::CastUntargeted {
            source: bad_handle,
            payment: Some(PlayerPayment {
                from_lots: BTreeMap::new(),
                graveyard_permission: None,
                use_granted_flashback: false,
                exile_cast_type: None,
                alternative_cost_source: None,
                spend: vec![ManaSpend {
                    color: ManaColor::Green,
                    amount: rc("1"),
                }],
                restricted_mana: vec![PlayerRestrictedManaSpend {
                    spell_number: None,
                    source_watermark: None,
                    additional_restriction: None,
                    color: ManaColor::Green,
                    restriction: PlayerManaRestriction::Predicate,
                    creature_type: None,
                    min_mana_value: None,
                    predicate: Some(crate::player_wire::PlayerManaPredicate::default()),
                    amount: rc("1"),
                }],
            }),
        },
    );
    let _ = rejected_proposal(&bad_view, &malformed);

    // Legal spend: casting legendary creature with legendary-predicate {G} succeeds.
    let good_payment = PlayerPayment {
        from_lots: BTreeMap::new(),
        graveyard_permission: None,
        use_granted_flashback: false,
        exile_cast_type: None,
        alternative_cost_source: None,
        spend: vec![ManaSpend {
            color: ManaColor::Green,
            amount: rc("1"),
        }],
        restricted_mana: vec![PlayerRestrictedManaSpend {
            spell_number: None,
            source_watermark: None,
            additional_restriction: None,
            color: ManaColor::Green,
            restriction: PlayerManaRestriction::Predicate,
            creature_type: None,
            min_mana_value: None,
            predicate: green_wire.predicate.clone(),
            amount: rc("1"),
        }],
    };
    let cast_leg = bridged(&funded, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&funded, 3)))
            .unwrap(),
        payment: Some(good_payment),
    });
    let resolved = resolve(&cast_leg);
    assert_eq!(
        resolved
            .execution()
            .window()
            .cards()
            .get(object(&resolved, 3))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn mana_predicate_max_mana_value_and_spend_rider_lossless_round_trip() {
    use crate::player_wire::{
        ManaColor, ManaSpend, PlayerManaPredicate, PlayerManaRestriction, PlayerPayment,
        PlayerRestrictedManaSpend, RulesCount,
    };
    use spellwake_engine::{
        characteristics::{
            Color, HexproofQuality, KeywordAbility, ProtectionFromQuality, SubtypeProtection,
        },
        combat::BandQuality,
        mana::{
            ManaRestriction, ManaSpendPredicate, ManaSpendRider, ManaSpendRiderKind,
            SpellManaClause,
        },
        object_identity::ObjectZone,
        program::EffectManaYield,
    };

    let vocab = vocabulary();
    let dragon = vocab
        .resolve_label("Dragon")
        .expect("Dragon creature type in vocabulary");
    let to_wire_seat = |seat: SeatId| match seat {
        A => Ok(viewer_a()),
        B => Ok(viewer_b()),
        _ => Err(NativeProjectionError::MissingNativeValue),
    };
    let to_native_seat = |seat_id: Uuid| {
        if seat_id == viewer_a() {
            Ok(A)
        } else if seat_id == viewer_b() {
            Ok(B)
        } else {
            Err(NativeBridgeError::InvalidReference)
        }
    };

    let cases = [
        ManaSpendPredicate {
            spell_clauses: vec![SpellManaClause {
                card_type: Some(CardType::Instant),
                max_mana_value: Some(3),
                ..Default::default()
            }],
            spend_rider: Some(ManaSpendRider {
                spell_clauses: vec![
                    SpellManaClause {
                        card_type: Some(CardType::Instant),
                        max_mana_value: Some(3),
                        ..Default::default()
                    },
                    SpellManaClause {
                        card_type: Some(CardType::Sorcery),
                        max_mana_value: Some(3),
                        ..Default::default()
                    },
                ],
                kind: ManaSpendRiderKind::ExileOnResolveLinked { optional: false },
            }),
            ..Default::default()
        },
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![SpellManaClause {
                min_mana_value: Some(6),
                ..Default::default()
            }],
            kind: ManaSpendRiderKind::CastDraw { amount: 1 },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::CommanderEntryCounters,
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::SharedCommanderTypeScry,
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![SpellManaClause {
                card_type: Some(CardType::Creature),
                ..Default::default()
            }],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::Haste,
                until_end_of_turn: true,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::BandsWithOther(BandQuality::LegendaryCreatures),
                until_end_of_turn: false,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
                    subtype: dragon,
                    creatures_only: true,
                    exclude_subtype: false,
                }),
                until_end_of_turn: true,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::ProtectionFrom(ProtectionFromQuality::Player(B)),
                until_end_of_turn: false,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Red)),
                until_end_of_turn: true,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::HexproofFrom(HexproofQuality::Subtype(dragon)),
                until_end_of_turn: false,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::EscapeEqualToManaCost { exile: 3 },
                until_end_of_turn: true,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::ForetellReduced {
                    generic_discount: 2,
                },
                until_end_of_turn: false,
            },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::EntryPlusOneCounters { amount: 2 },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::CastGainLife { amount: 3 },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::CastScry { amount: 2 },
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::GrantRiot,
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn,
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::CantBeCountered,
        }),
        ManaSpendPredicate::from_spend_rider(ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::CastCopySpell,
        }),
    ];

    for mut expected in cases {
        expected.canonicalize();
        let projected =
            crate::native_game::projection::project_mana_predicate(&expected, &vocab, to_wire_seat)
                .expect("project mana predicate");
        let json = serde_json::to_string(&projected).expect("serialize wire predicate");
        let wire: PlayerManaPredicate =
            serde_json::from_str(&json).expect("deserialize wire predicate");
        assert!(wire == projected);
        let translated =
            crate::native_game::translate::translate_mana_predicate(&wire, &vocab, to_native_seat)
                .expect("translate mana predicate");
        assert_eq!(translated, expected);
    }

    // End-to-end check: max_mana_value survives projection and enforces atomically on cast.
    let rc = |n: &str| RulesCount::try_from(n.to_owned()).unwrap();
    let mut small_spell_pred = ManaSpendPredicate {
        spell_clauses: vec![SpellManaClause {
            card_type: Some(CardType::Creature),
            max_mana_value: Some(1),
            ..Default::default()
        }],
        ..Default::default()
    };
    small_spell_pred.canonicalize();
    let producer = instant(
        BodyTarget::None,
        vec![Instruction::MutatePlayer(Box::new(
            spellwake_engine::toolbox::MutatePlayerSpec::add_mana(
                spellwake_engine::program::ResolvingPlayer::Controller,
                EffectManaYield::RestrictedFixed {
                    bundle: [(ManaType::Green, 2.into())].into(),
                    restriction: ManaRestriction::Predicate(small_spell_pred),
                },
            ),
        ))],
    );
    let mut one_drop_cost = ManaCost::free();
    one_drop_cost.required.insert(ManaType::Green, 1.into());
    let one_drop = Program::creature(Some(one_drop_cost), 1.into(), 1.into(), BTreeSet::new());

    let mut two_drop_cost = ManaCost::free();
    two_drop_cost.required.insert(ManaType::Green, 2.into());
    let two_drop = Program::creature(Some(two_drop_cost), 2.into(), 2.into(), BTreeSet::new());

    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, producer),
        card(2, A, ObjectDestination::Hand, one_drop),
        card(3, A, ObjectDestination::Hand, two_drop),
    ]);
    let cast_prod = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let funded = resolve(&cast_prod);
    let mut view = scope(&funded, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    let seat_a = snap
        .players
        .iter()
        .find(|s| s.seat_id == viewer_a())
        .unwrap();
    let wire_entry = seat_a
        .restricted_mana
        .first()
        .expect("projected restricted mana");
    assert_eq!(
        wire_entry.predicate.as_ref().unwrap().spell_clauses[0].max_mana_value,
        Some(1)
    );

    // Casting the MV 2 creature must be rejected atomically.
    let mut bad_view = scope(&funded, viewer_a());
    let two_drop_handle = bad_view
        .issue(NativeReference::Object(object(&funded, 3)))
        .unwrap();
    let bad_cmd = command(
        &bad_view,
        PlayerAction::CastUntargeted {
            source: two_drop_handle,
            payment: Some(PlayerPayment {
                from_lots: BTreeMap::new(),
                graveyard_permission: None,
                use_granted_flashback: false,
                exile_cast_type: None,
                alternative_cost_source: None,
                spend: vec![ManaSpend {
                    color: ManaColor::Green,
                    amount: rc("2"),
                }],
                restricted_mana: vec![PlayerRestrictedManaSpend {
                    spell_number: None,
                    source_watermark: None,
                    additional_restriction: None,
                    color: ManaColor::Green,
                    restriction: PlayerManaRestriction::Predicate,
                    creature_type: None,
                    min_mana_value: None,
                    predicate: wire_entry.predicate.clone(),
                    amount: rc("2"),
                }],
            }),
        },
    );
    let _ = rejected_proposal(&bad_view, &bad_cmd);

    // Casting the MV 1 creature succeeds using the round-tripped wire predicate.
    let cast_one = bridged(&funded, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&funded, 2)))
            .unwrap(),
        payment: Some(PlayerPayment {
            from_lots: BTreeMap::new(),
            graveyard_permission: None,
            use_granted_flashback: false,
            exile_cast_type: None,
            alternative_cost_source: None,
            spend: vec![ManaSpend {
                color: ManaColor::Green,
                amount: rc("1"),
            }],
            restricted_mana: vec![PlayerRestrictedManaSpend {
                spell_number: None,
                source_watermark: None,
                additional_restriction: None,
                color: ManaColor::Green,
                restriction: PlayerManaRestriction::Predicate,
                creature_type: None,
                min_mana_value: None,
                predicate: wire_entry.predicate.clone(),
                amount: rc("1"),
            }],
        }),
    });
    let resolved = resolve(&cast_one);
    assert_eq!(
        resolved
            .execution()
            .window()
            .cards()
            .get(object(&resolved, 2))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn populate_auto_resolves_singleton_prompts_on_multiple_and_rejects_invalid_atomically() {
    use crate::player_wire::{DecisionKind, PlayerDomain};
    use spellwake_engine::{
        effects::ResolutionSelectionKind,
        object_identity::ObjectZone,
        token::{TokenCreation, TokenDefinition, TokenName},
    };

    let vocab = vocabulary();
    let make_token = |p: i64, t: i64| {
        TokenDefinition::new(
            Program::creature(None, p.into(), t.into(), BTreeSet::new()),
            TokenName::Default {
                ordered_subtypes: vec![],
            },
            &vocab,
        )
        .unwrap()
    };
    // First verify deterministic singleton auto-resolution (1 creature token -> auto-copies without prompting).
    let singleton_spell = instant(
        BodyTarget::None,
        vec![
            Instruction::CreateTokens {
                creations: vec![TokenCreation::one(make_token(1, 1))],
            },
            Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec::populate(),
            )),
        ],
    );
    let singleton_source = main_state(vec![card(1, A, ObjectDestination::Hand, singleton_spell)]);
    let singleton_cast = bridged(&singleton_source, viewer_a(), |v| {
        PlayerAction::CastUntargeted {
            source: v
                .issue(NativeReference::Object(object(&singleton_source, 1)))
                .unwrap(),
            payment: None,
        }
    });
    let singleton_done = resolve(&singleton_cast);
    assert!(singleton_done.pending_decision().is_none());
    assert_eq!(
        singleton_done
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
            .count(),
        2
    );

    // Multi-token Populate: 2 creature tokens + 1 nontoken creature -> prompts over the 2 tokens only.
    let setup_spell = instant(
        BodyTarget::None,
        vec![
            Instruction::CreateTokens {
                creations: vec![TokenCreation::one(make_token(1, 1))],
            },
            Instruction::CreateTokens {
                creations: vec![TokenCreation::one(make_token(3, 3))],
            },
            Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec::populate(),
            )),
        ],
    );
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, setup_spell),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        ),
    ]);
    let cast = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let pending = resolve(&cast);

    // Must prompt with ResolutionSelectionKind::Populate over the 2 creature tokens (excluding the nontoken creature).
    let Some(RuleFrame::ResolutionSelect(frame)) = pending.pending_decision().map(|p| p.frame())
    else {
        panic!("expected ResolutionSelect decision for Populate");
    };
    assert_eq!(frame.operation(), ResolutionSelectionKind::Populate);
    assert_eq!(frame.domain().len(), 2);
    assert_eq!(frame.minimum(), 1);
    assert_eq!(frame.required(), 1);
    let nontoken = object(&pending, 2);
    assert!(!frame.domain().contains(&nontoken));

    // Verify wire projection emits SelectResolution with minimum=1, maximum=1.
    let mut view = scope(&pending, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    assert_eq!(snap.decisions.len(), 1);
    assert_eq!(snap.decisions[0].kind, DecisionKind::SelectResolution);
    let PlayerDomain::Objects {
        objects,
        minimum,
        maximum,
        ..
    } = &snap.decisions[0].domain
    else {
        panic!("expected Objects domain for Populate");
    };
    assert_eq!(objects.len(), 2);
    assert_eq!(*minimum.as_rules_integer(), 1.into());
    assert_eq!(*maximum.as_rules_integer(), 1.into());

    // Atomic invalid reply: empty selection and nontoken creature must both fail without mutating state.
    let dec_handle = view
        .issue(NativeReference::Decision(
            pending.pending_decision().unwrap().id(),
        ))
        .unwrap();
    let empty_cmd = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle.clone(),
            response: PlayerChoice::Objects { objects: vec![] },
        },
    );
    let _ = rejected_proposal(&view, &empty_cmd);

    let nontoken_handle = view.issue(NativeReference::Object(nontoken)).unwrap();
    let bad_obj_cmd = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle,
            response: PlayerChoice::Objects {
                objects: vec![nontoken_handle],
            },
        },
    );
    let _ = rejected_proposal(&view, &bad_obj_cmd);

    // Legal reply: choose the second creature token and verify a 3rd creature token enters the battlefield.
    let chosen = frame.domain()[1];
    let done = reply(
        &pending,
        |v| PlayerChoice::Objects {
            objects: vec![v.issue(NativeReference::Object(chosen)).unwrap()],
        },
        DecisionReply::SelectResolution(vec![chosen]),
    );
    let token_count = done
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .count();
    assert_eq!(token_count, 3);
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn reveal_top_two_piles_fact_or_fiction_and_steam_augury_round_trip_and_reject_invalid_atomically()
{
    use crate::player_wire::{DecisionKind, PlayerDomain};
    use spellwake_engine::{
        object_identity::ObjectZone,
        program::{LookTopKeepDest, LookTopRestDest, ValueExpr},
    };

    // Steam Augury mode: controller (A) divides top 3 cards into two piles, opponent (B) chooses a pile
    // -> chosen pile goes to A's hand, other pile goes to A's graveyard.
    let steam_augury = instant(
        BodyTarget::None,
        vec![Instruction::MutatePlayer(Box::new(
            spellwake_engine::toolbox::MutatePlayerSpec::reveal_top_two_piles(
                ValueExpr::Literal(3.into()),
                true,
                false,
                LookTopKeepDest::Hand,
                LookTopRestDest::Graveyard,
            ),
        ))],
    );
    let vanilla = || Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, steam_augury),
        card(2, A, ObjectDestination::LibraryTop, vanilla()),
        card(3, A, ObjectDestination::LibraryTop, vanilla()),
        card(4, A, ObjectDestination::LibraryTop, vanilla()),
    ]);
    let cast = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let divide_pending = resolve(&cast);

    // Controller A divides the 3 revealed cards.
    let dec = divide_pending.pending_decision().expect("divide decision");
    assert_eq!(dec.chooser(), A);
    let RuleFrame::RevealedPiles(frame) = dec.frame() else {
        panic!("expected RevealedPiles divide frame");
    };
    let spellwake_engine::effects::PileChoice::Divide(cards) = frame.choice() else {
        panic!("expected PileChoice::Divide");
    };
    assert_eq!(cards.len(), 3);
    let first_pile = vec![cards[0]];

    // Atomic rejection of out-of-domain card in Divide.
    let mut view_a = scope(&divide_pending, viewer_a());
    let snap_a = super::projection::project_test(&mut view_a).unwrap();
    assert_eq!(snap_a.decisions.len(), 1);
    assert_eq!(snap_a.decisions[0].kind, DecisionKind::LibrarySearch);
    assert!(matches!(
        snap_a.decisions[0].domain,
        PlayerDomain::LibrarySearch {
            mode: crate::player_wire::PlayerSearchMode::DividePile,
            ..
        }
    ));
    let dec_handle_a = view_a.issue(NativeReference::Decision(dec.id())).unwrap();
    // Atomic rejection of out-of-domain object (e.g., an object not among the 3 revealed cards).
    let bad_obj = view_a
        .issue(NativeReference::Object(object(&divide_pending, 1)))
        .unwrap();
    let bad_divide = command(
        &view_a,
        PlayerAction::Choose {
            decision: dec_handle_a,
            response: PlayerChoice::Objects {
                objects: vec![bad_obj],
            },
        },
    );
    let _ = rejected_proposal(&view_a, &bad_divide);

    let take_pending = reply(
        &divide_pending,
        |v| PlayerChoice::Objects {
            objects: vec![v.issue(NativeReference::Object(first_pile[0])).unwrap()],
        },
        DecisionReply::SelectResolution(first_pile.clone()),
    );

    // Opponent B chooses pile 1 or pile 2.
    let take_dec = take_pending.pending_decision().expect("take decision");
    assert_eq!(take_dec.chooser(), B);
    let mut view_b = scope(&take_pending, viewer_b());
    let snap_b = super::projection::project_test(&mut view_b).unwrap();
    let PlayerDomain::Number {
        piles: Some([first, second]),
        ..
    } = &snap_b.decisions[0].domain
    else {
        panic!("expected visible pile membership");
    };
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 2);
    assert!(first.iter().chain(second).all(|handle| {
        snap_b
            .visible_objects
            .iter()
            .any(|object| &object.handle == handle)
    }));
    assert!(matches!(
        view_b.reference(&first[0]).unwrap(),
        NativeReference::Object(id) if id == first_pile[0]
    ));
    let dec_handle_b = view_b
        .issue(NativeReference::Decision(take_dec.id()))
        .unwrap();
    // Atomic rejection of invalid pile index 3.
    let bad_pile = command(
        &view_b,
        PlayerAction::Choose {
            decision: dec_handle_b,
            response: PlayerChoice::Number { value: 3.into() },
        },
    );
    let _ = rejected_proposal(&view_b, &bad_pile);

    // Legal reply: B chooses pile 1 (1 card -> A's hand; 2 cards -> A's graveyard).
    let after_take = bridged(&take_pending, viewer_b(), |v| PlayerAction::Choose {
        decision: v.issue(NativeReference::Decision(take_dec.id())).unwrap(),
        response: PlayerChoice::Number { value: 1.into() },
    });
    // Complete graveyard ordering if 2 cards enter graveyard simultaneously.
    let done = if let Some(order_dec) = after_take.pending_decision() {
        let RuleFrame::RevealedPiles(ord_frame) = order_dec.frame() else {
            panic!("expected graveyard order frame");
        };
        let spellwake_engine::effects::PileChoice::GraveyardOrder(gy_cards) = ord_frame.choice()
        else {
            panic!("expected PileChoice::GraveyardOrder");
        };
        let gy_vec = gy_cards.clone();
        reply(
            &after_take,
            |v| PlayerChoice::Ordering {
                ordered: gy_vec
                    .iter()
                    .map(|id| v.issue(NativeReference::Object(*id)).unwrap())
                    .collect(),
            },
            DecisionReply::OrderResolutionGraveyard(gy_vec.clone()),
        )
    } else {
        after_take
    };
    let hand_count = done
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(A))
        .count();
    let gy_count = done
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Graveyard(A))
        .count();
    assert_eq!(hand_count, 1);
    assert!(gy_count >= 2);
}

#[test]
#[ignore = "requires explicitly supplied genuine vocabulary"]
fn choose_objects_distinct_powers_keep_vs_rest_and_random_player_reject_invalid_atomically() {
    use crate::player_wire::{DecisionKind, PlayerPromptReply};
    use spellwake_engine::{
        object_identity::ObjectZone,
        program::{CardTypeMask, ObjectClause, ObjectFilter, ValueExpr},
        toolbox::{
            GraveyardSemantics, ObjectQuery, PlayerSelector, PromptChoiceReply, PromptChoiceSpec,
            PromptDomain, QueryZone, ResolvedPromptDomain, ZoneDest, ZoneOpSpec,
        },
    };

    let creature_filter = || {
        let mut clause = ObjectClause::any();
        clause.any_types = CardTypeMask::CREATURE;
        ObjectFilter::Clause(clause)
    };

    // 1. PromptChoiceSpec::choose_objects with distinct_powers = true + unchosen destroy followup:
    // 3 creatures on battlefield with powers 2, 2, and 3.
    // Choosing both power-2 creatures must be atomically rejected; choosing one power-2 and one
    // power-3 creature must succeed and destroy the remaining power-2 creature.
    let unchosen = PromptChoiceSpec::unchosen_binding();
    let spell = instant(
        BodyTarget::None,
        vec![
            Instruction::PromptChoice(Box::new(PromptChoiceSpec::choose_objects(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ObjectQuery::zone(QueryZone::Battlefield, creature_filter()),
                ValueExpr::Literal(0.into()),
                ValueExpr::Literal(99.into()),
                true,
                None,
                Some(unchosen),
            ))),
            Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::Bound(unchosen),
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Destroy {
                        allow_regenerate: true,
                    },
                },
            ))),
        ],
    );
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, spell),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        ),
        card(
            3,
            A,
            ObjectDestination::Battlefield { controller: A },
            Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        ),
        card(
            4,
            B,
            ObjectDestination::Battlefield { controller: B },
            Program::creature(None, 3.into(), 3.into(), BTreeSet::new()),
        ),
    ]);
    let cast = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let pending = resolve(&cast);
    let dec = pending.pending_decision().expect("choose objects decision");
    let RuleFrame::PromptChoice(frame) = dec.frame() else {
        panic!("expected PromptChoice frame");
    };
    let ResolvedPromptDomain::Objects { candidates, .. } = &frame.domain else {
        panic!("expected Objects prompt domain");
    };
    assert_eq!(candidates.len(), 3);

    let c2 = object(&pending, 2);
    let c3 = object(&pending, 3);
    let c4 = object(&pending, 4);

    // Atomic invalid reply: picking two creatures with the same power (2 and 2) must fail without mutating state.
    let mut view = scope(&pending, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    assert_eq!(snap.decisions.len(), 1);
    assert_eq!(snap.decisions[0].kind, DecisionKind::PromptChoice);
    let dec_handle = view.issue(NativeReference::Decision(dec.id())).unwrap();
    let h2 = view.issue(NativeReference::Object(c2)).unwrap();
    let h3 = view.issue(NativeReference::Object(c3)).unwrap();
    let bad_dup_power = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle,
            response: PlayerChoice::PromptChoice {
                reply: PlayerPromptReply::Objects {
                    objects: vec![h2, h3],
                },
            },
        },
    );
    let _ = rejected_proposal(&view, &bad_dup_power);

    // Legal reply: pick c2 (power 2) and c4 (power 3) -> c3 (unchosen power 2) is destroyed!
    let done = reply(
        &pending,
        |v| PlayerChoice::PromptChoice {
            reply: PlayerPromptReply::Objects {
                objects: vec![
                    v.issue(NativeReference::Object(c2)).unwrap(),
                    v.issue(NativeReference::Object(c4)).unwrap(),
                ],
            },
        },
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![c2, c4])),
    );
    assert!(done.pending_decision().is_none());
    assert_eq!(
        done.execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Battlefield)
            .count(),
        2
    );
    assert_eq!(
        done.execution()
            .window()
            .cards()
            .get(object(&done, 3))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(A)
    );

    // 2. PromptDomain::random_player(true) in 2-player game deterministically binds singleton opponent B.
    let rand_spell = instant(
        BodyTarget::None,
        vec![
            Instruction::PromptChoice(Box::new(PromptChoiceSpec::choose_value(
                ResolvingPlayer::Controller,
                PromptDomain::random_player(true),
            ))),
            Instruction::AdjustLife(Box::new(spellwake_engine::toolbox::AdjustLifeSpec::lose(
                spellwake_engine::toolbox::PlayerSelector::Group(AffectedPlayers::One(
                    ResolvingPlayer::ChosenPlayer,
                )),
                ValueExpr::Literal(2.into()),
            ))),
        ],
    );
    let rand_src = main_state(vec![card(1, A, ObjectDestination::Hand, rand_spell)]);
    let rand_cast = bridged(&rand_src, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&rand_src, 1)))
            .unwrap(),
        payment: None,
    });
    let rand_done = resolve(&rand_cast);
    assert!(rand_done.pending_decision().is_none());
    assert_eq!(rand_done.execution().life_total(B), Some(&18.into()));
}

#[test]
fn damage_source_choice_projects_public_labels_round_trips_wire_and_rejects_invalid_atomically() {
    use crate::player_wire::{DecisionKind, PlayerDomain};
    use spellwake_engine::{
        activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
        characteristics::Color,
        damage::{
            DamageSourceChoiceFilter, DamageSourceId, PreventionRecipientSpec,
            PreventionSourceSpec, TurnPreventionSpec,
        },
        mana::ManaCost,
    };

    let mut red_pinger = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    red_pinger.color_indicator = Some(BTreeSet::from([Color::Red]));
    red_pinger.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_ANY_TARGET,
            vec![Instruction::DealDamage(Box::new(
                spellwake_engine::toolbox::DealDamageSpec {
                    source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                    amount: spellwake_engine::program::DamageAmountSpec::Expr(
                        spellwake_engine::program::ValueExpr::literal(2),
                    ),
                    exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                },
            ))],
        ),
    });

    let mut green_pinger = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    green_pinger.color_indicator = Some(BTreeSet::from([Color::Green]));
    green_pinger.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_ANY_TARGET,
            vec![Instruction::DealDamage(Box::new(
                spellwake_engine::toolbox::DealDamageSpec {
                    source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                    amount: spellwake_engine::program::DamageAmountSpec::Expr(
                        spellwake_engine::program::ValueExpr::literal(2),
                    ),
                    exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                },
            ))],
        ),
    });

    let prevent_spell = instant(
        BodyTarget::None,
        vec![Instruction::ApplyContinuous(Box::new(
            spellwake_engine::toolbox::ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                combat_only: false,
                source: PreventionSourceSpec::ChosenSource(DamageSourceChoiceFilter::Any),
                recipient: PreventionRecipientSpec::Controller,
                both_directions: false,
            }),
        ))],
    );

    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, prevent_spell),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            red_pinger,
        ),
        card(
            3,
            B,
            ObjectDestination::Battlefield { controller: B },
            green_pinger.clone(),
        ),
        // Card 4 sits in B's private hand: MUST NOT appear in A's DamageSourceChoice options!
        card(4, B, ObjectDestination::Hand, green_pinger),
    ]);

    let cast = bridged(&source, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
        payment: None,
    });
    let pending = resolve(&cast);
    let dec = pending
        .pending_decision()
        .expect("DamageSourceChoice decision expected");
    let RuleFrame::DamageSourceChoice(frame) = dec.frame() else {
        panic!("expected DamageSourceChoice frame");
    };
    let c2 = object(&pending, 2);
    let c3 = object(&pending, 3);
    let hidden_c4 = object(&pending, 4);
    assert!(frame.sources().contains(&DamageSourceId::Object(c2)));
    assert!(frame.sources().contains(&DamageSourceId::Object(c3)));
    assert!(!frame.sources().contains(&DamageSourceId::Object(hidden_c4)));

    // Project wire snapshot for viewer A and verify DecisionKind::DamageSource + Options domain.
    let mut view = scope(&pending, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    assert_eq!(snap.decisions.len(), 1);
    assert_eq!(snap.decisions[0].kind, DecisionKind::DamageSource);
    assert_eq!(
        snap.decisions[0].subject_label.as_deref(),
        Some("Choose a source of damage.")
    );
    let PlayerDomain::Options { options, query } = &snap.decisions[0].domain else {
        panic!("expected PlayerDomain::Options");
    };
    assert!(query.is_none());
    assert_eq!(options.len(), frame.sources().len());

    // Atomic invalid reply 1: wrong reference kind (passing battlefield Object handle instead of DamageSource option).
    let dec_handle = view.issue(NativeReference::Decision(dec.id())).unwrap();
    let bad_obj_handle = view.issue(NativeReference::Object(c2)).unwrap();
    let wrong_ref = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle.clone(),
            response: PlayerChoice::Option {
                option: bad_obj_handle,
            },
        },
    );
    assert!(matches!(
        rejected_proposal(&view, &wrong_ref),
        Err(NativeBridgeError::WrongReferenceKind)
    ));

    // Atomic invalid reply 2: wrong choice payload kind (Target instead of Option).
    let wrong_choice = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle,
            response: PlayerChoice::Target {
                target: PlayerTarget::Seat {
                    seat_id: viewer_a(),
                },
            },
        },
    );
    assert!(rejected_proposal(&view, &wrong_choice).is_err());

    // Legal wire round-trip choosing c3 (opponent's green pinger).
    let done = reply(
        &pending,
        |v| PlayerChoice::Option {
            option: v
                .issue(NativeReference::DamageSource(DamageSourceId::Object(c3)))
                .unwrap(),
        },
        DecisionReply::ChooseDamageSource(DamageSourceId::Object(c3)),
    );
    assert!(done.pending_decision().is_none());

    // Verify c3 pinging A is prevented while c2 pinging A is NOT prevented.
    let pass_a = bridged(&done, viewer_a(), |_| PlayerAction::Pass {});
    let ping_c3 = bridged(&pass_a, viewer_b(), |v| PlayerAction::ActivateAbility {
        source: v
            .issue(NativeReference::Object(object(&pass_a, 3)))
            .unwrap(),
        ability: v
            .issue(NativeReference::ActivatedAbility {
                source: object(&pass_a, 3),
                ability: spellwake_engine::characteristics::ActivatedAbilityKey::Printed(
                    ActivatedAbilityId(1),
                ),
            })
            .unwrap(),
        target: PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
        payment: None,
    });
    let pass_b = bridged(&ping_c3, viewer_b(), |_| PlayerAction::Pass {});
    let after_c3 = bridged(&pass_b, viewer_a(), |_| PlayerAction::Pass {});
    assert_eq!(after_c3.execution().life_total(A), Some(&20.into()));

    let ping_c2 = bridged(&after_c3, viewer_a(), |v| PlayerAction::ActivateAbility {
        source: v
            .issue(NativeReference::Object(object(&after_c3, 2)))
            .unwrap(),
        ability: v
            .issue(NativeReference::ActivatedAbility {
                source: object(&after_c3, 2),
                ability: spellwake_engine::characteristics::ActivatedAbilityKey::Printed(
                    ActivatedAbilityId(1),
                ),
            })
            .unwrap(),
        target: PlayerTarget::Seat {
            seat_id: viewer_a(),
        },
        payment: None,
    });
    let after_c2 = resolve(&ping_c2);
    assert_eq!(after_c2.execution().life_total(A), Some(&18.into()));
}

#[test]
fn prompt_choice_single_wire_packet_round_trips_and_rejects_invalid_atomically() {
    use crate::player_wire::{
        DecisionKind, PlayerDomain, PlayerPromptCategory, PlayerPromptDomain, PlayerPromptReply,
    };
    use spellwake_engine::{
        program::{Instruction, ObjectFilter, Program, ResolvingPlayer},
        toolbox::{
            BindingId, ChoiceCategory, ObjectQuery, PlayerSelector, PromptChoiceReply,
            PromptChoiceSpec, PromptDomain, QueryZone, TagKey,
        },
    };
    let bear = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    let pending = start(
        vec![Instruction::PromptChoice(Box::new(PromptChoiceSpec {
            chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
            domain: PromptDomain::Partition {
                query: ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::creature()),
                pile_count: 2,
                min_per_pile: 0,
            },
            category: ChoiceCategory::PileSplit,
            bind_to: BindingId(0),
            bind_unchosen: None,
            tag_partition: Some(TagKey::Partition(3)),
            auto_resolve_trivial: false,
            option_branches: Vec::new(),
        }))],
        vec![
            card(
                2,
                A,
                ObjectDestination::Battlefield { controller: A },
                bear.clone(),
            ),
            card(3, B, ObjectDestination::Battlefield { controller: B }, bear),
        ],
    );
    let dec = pending
        .pending_decision()
        .expect("expected PromptChoice pending");
    let mut view = scope(&pending, viewer_a());
    let snap = super::projection::project_test(&mut view).unwrap();
    assert_eq!(snap.decisions.len(), 1);
    assert_eq!(snap.decisions[0].kind, DecisionKind::PromptChoice);
    let PlayerDomain::PromptChoice {
        category,
        prompt:
            PlayerPromptDomain::Partition {
                candidates,
                pile_count,
                min_per_pile,
            },
    } = &snap.decisions[0].domain
    else {
        panic!("expected PlayerDomain::PromptChoice(Partition)");
    };
    assert_eq!(*category, PlayerPromptCategory::PileSplit);
    assert_eq!(*pile_count, 2);
    assert_eq!(*min_per_pile, 0);
    assert_eq!(candidates.len(), 2);

    let c2 = object(&pending, 2);
    let c3 = object(&pending, 3);
    let h2 = view.issue(NativeReference::Object(c2)).unwrap();
    let dec_handle = view.issue(NativeReference::Decision(dec.id())).unwrap();

    // Atomic rejection: wrong payload kind (Number for Partition).
    let wrong_kind = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle.clone(),
            response: PlayerChoice::PromptChoice {
                reply: PlayerPromptReply::Number { value: 1.into() },
            },
        },
    );
    assert!(rejected_proposal(&view, &wrong_kind).is_err());

    // Atomic rejection: incomplete partition missing c3.
    let incomplete = command(
        &view,
        PlayerAction::Choose {
            decision: dec_handle,
            response: PlayerChoice::PromptChoice {
                reply: PlayerPromptReply::Partition {
                    piles: vec![vec![h2.clone()], vec![]],
                },
            },
        },
    );
    assert!(rejected_proposal(&view, &incomplete).is_err());

    // Legal wire round-trip partitioning c2 into pile 0 and c3 into pile 1.
    let done = reply(
        &pending,
        |v| PlayerChoice::PromptChoice {
            reply: PlayerPromptReply::Partition {
                piles: vec![
                    vec![v.issue(NativeReference::Object(c2)).unwrap()],
                    vec![v.issue(NativeReference::Object(c3)).unwrap()],
                ],
            },
        },
        DecisionReply::PromptChoice(PromptChoiceReply::Partition(vec![vec![c2], vec![c3]])),
    );
    assert!(done.pending_decision().is_none());
    assert_eq!(
        done.execution().object_tags().partition_members(3, 0),
        vec![object(&done, 2)]
    );
    assert_eq!(
        done.execution().object_tags().partition_members(3, 1),
        vec![object(&done, 3)]
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn trample_over_a_planeswalker_reaches_the_player_only_after_lethal_loyalty() {
    use crate::player_wire::{AttackerAssignment, CombatAllocation, PlayerDomain};
    use spellwake_engine::{
        combat::{AttackDeclaration, CombatDamageAssignment},
        damage::DamageRecipient,
        effects::CounterKind,
        object_identity::ObjectZone,
        turn::{Step, TurnStart},
    };
    for animated in [false, true] {
        let mut walker = if animated {
            Program::creature(None, 3.into(), 10.into(), BTreeSet::new())
        } else {
            Program::artifact(None, vec![])
        };
        walker.card_types = BTreeSet::from([CardType::Planeswalker]);
        if animated {
            walker.card_types.insert(CardType::Creature);
        }
        walker.printed_loyalty = Some(3.into());
        let seed = seed(vec![
            card(
                1,
                A,
                ObjectDestination::Battlefield { controller: A },
                combat_fixture_program("Haste\nTrample over planeswalkers"),
            ),
            card(
                2,
                B,
                ObjectDestination::Battlefield { controller: B },
                walker,
            ),
        ]);
        let game = GameState::initialize_scheduled_with_setup(
            GameId(91),
            context(&seed.creature_vocabulary),
            seed,
            TurnStart {
                number: 3,
                step: Step::DeclareAttackers,
            },
            |game| {
                let permanent = object(game, 2);
                game.seed_permanent_counter(permanent, CounterKind::Loyalty, 3.into())?;
                if animated {
                    game.seed_permanent_tapped(permanent, true)?;
                }
                Ok(())
            },
        )
        .unwrap()
        .into_state();
        let attacker = object(&game, 1);
        let walker = object(&game, 2);
        let declared = reply(
            &game,
            |view| PlayerChoice::Attackers {
                assignments: vec![AttackerAssignment {
                    band: None,
                    attacker: view.issue(NativeReference::Object(attacker)).unwrap(),
                    defender: PlayerTarget::Object {
                        handle: view.issue(NativeReference::Object(walker)).unwrap(),
                    },
                }],
            },
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker,
                defender: B,
                defending_planeswalker: Some(walker),
            }]),
        );
        let blockers = pass_current(&pass_current(&declared));
        let pending = pass_current(&pass_current(&blockers));
        let before = pending.clone();
        let mut view = scope(&pending, viewer_a());
        let snapshot = super::projection::project_test(&mut view).unwrap();
        let decision = &snapshot.decisions[0];
        let PlayerDomain::CombatDamage { sources } = &decision.domain else {
            panic!("damage decision")
        };
        let [source] = sources.as_slice() else {
            panic!("one attacking source")
        };
        let handle = source.defending_object.as_ref().unwrap();
        assert_eq!(source.trample_lethal.len(), 1);
        assert!(
            &source.trample_lethal[0].blocker == handle
                && source.trample_lethal[0].amount == count(3)
        );
        let observer = super::projection::project_test(&mut scope(&pending, viewer_b())).unwrap();
        assert!(observer.decisions.is_empty());
        let zero = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::CombatDamage {
                    assignments: vec![
                        CombatAllocation {
                            source: source.source.clone(),
                            target: PlayerTarget::Object {
                                handle: handle.clone(),
                            },
                            amount: count(5),
                        },
                        CombatAllocation {
                            source: source.source.clone(),
                            target: PlayerTarget::Seat {
                                seat_id: viewer_b(),
                            },
                            amount: count(0),
                        },
                    ],
                },
            },
        );
        assert!(
            decision
                .validate_response(&zero, viewer_a(), &[viewer_a(), viewer_b()], &[])
                .is_err()
        );
        assert!(view.propose(&zero).is_err());
        assert_eq!(pending, before);
        for loyalty in 0..=5 {
            let assignments = [
                (
                    PlayerTarget::Object {
                        handle: handle.clone(),
                    },
                    loyalty,
                ),
                (
                    PlayerTarget::Seat {
                        seat_id: viewer_b(),
                    },
                    5 - loyalty,
                ),
            ]
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(target, n)| CombatAllocation {
                source: source.source.clone(),
                target,
                amount: count(n),
            })
            .collect();
            let cmd = command(
                &view,
                PlayerAction::Choose {
                    decision: decision.decision.clone(),
                    response: PlayerChoice::CombatDamage { assignments },
                },
            );
            assert_eq!(
                decision
                    .validate_response(&cmd, viewer_a(), &[viewer_a(), viewer_b()], &[])
                    .is_ok(),
                loyalty >= 3
            );
            if loyalty < 3 {
                assert!(view.propose(&cmd).is_err());
                assert_eq!(pending, before);
                continue;
            }
            let result = view.propose(&cmd).unwrap();
            let GameCommand::Reply {
                choice: DecisionReply::AssignCombatDamage(rows),
                ..
            } = &result.native_input().command
            else {
                panic!("damage reply")
            };
            assert!(rows.contains(&CombatDamageAssignment {
                source: attacker,
                target: DamageRecipient::Planeswalker(walker),
                amount: loyalty.into(),
            }));
            let done = result.into_parts().3.into_state();
            assert_eq!(done.execution().life_total(B), Some(&(15 + loyalty).into()));
            assert_eq!(
                done.execution()
                    .window()
                    .cards()
                    .get(object(&done, 2))
                    .unwrap()
                    .zone(),
                ObjectZone::Graveyard(B)
            );
        }
        let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
        let done = view.propose(&fallback).unwrap().into_parts().3.into_state();
        assert_eq!(done.execution().life_total(B), Some(&18.into()));
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn a_single_damage_point_above_the_safe_client_integer_boundary_survives_submission() {
    use crate::player_wire::{AttackerAssignment, CombatAllocation, PlayerDomain};
    use spellwake_engine::{
        characteristics::KeywordAbility,
        combat::AttackDeclaration,
        effects::CounterKind,
        object_identity::ObjectZone,
        turn::{Step, TurnStart},
    };
    let loyalty = 9_007_199_254_740_993_i64;
    let attacker = Program::creature(None, (loyalty + 2).into(), 5.into(), BTreeSet::new())
        .with_printed_keywords([
            KeywordAbility::Haste,
            KeywordAbility::TrampleOverPlaneswalkers,
        ]);
    let mut walker = Program::artifact(None, vec![]);
    walker.card_types = BTreeSet::from([CardType::Planeswalker]);
    walker.printed_loyalty = Some(loyalty.into());
    let seed = seed(vec![
        card(
            1,
            A,
            ObjectDestination::Battlefield { controller: A },
            attacker,
        ),
        card(
            2,
            B,
            ObjectDestination::Battlefield { controller: B },
            walker,
        ),
    ]);
    let game = GameState::initialize_scheduled_with_setup(
        GameId(93),
        context(&seed.creature_vocabulary),
        seed,
        TurnStart {
            number: 3,
            step: Step::DeclareAttackers,
        },
        |game| {
            let permanent = object(game, 2);
            game.seed_permanent_counter(permanent, CounterKind::Loyalty, loyalty.into())
        },
    )
    .unwrap()
    .into_state();
    let attacker = object(&game, 1);
    let walker = object(&game, 2);
    let declared = reply(
        &game,
        |view| PlayerChoice::Attackers {
            assignments: vec![AttackerAssignment {
                band: None,
                attacker: view.issue(NativeReference::Object(attacker)).unwrap(),
                defender: PlayerTarget::Object {
                    handle: view.issue(NativeReference::Object(walker)).unwrap(),
                },
            }],
        },
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker,
            defender: B,
            defending_planeswalker: Some(walker),
        }]),
    );
    let blockers = pass_current(&pass_current(&declared));
    let pending = pass_current(&pass_current(&blockers));
    let before = pending.clone();
    let mut view = scope(&pending, viewer_a());
    let snapshot = super::projection::project_test(&mut view).unwrap();
    let decision = &snapshot.decisions[0];
    let PlayerDomain::CombatDamage { sources } = &decision.domain else {
        panic!("damage assignment");
    };
    let source = &sources[0];
    assert!(source.total == count(loyalty + 2));
    assert!(source.trample_lethal[0].amount == count(loyalty));
    assert!(
        super::projection::project_test(&mut scope(&pending, viewer_b()))
            .unwrap()
            .decisions
            .is_empty()
    );
    for (walking, player, legal) in [
        (loyalty - 1, 3, false),
        (loyalty, 1, false),
        (loyalty + 1, 1, true),
    ] {
        let cmd = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::CombatDamage {
                    assignments: vec![
                        CombatAllocation {
                            source: source.source.clone(),
                            target: PlayerTarget::Object {
                                handle: source.defending_object.clone().unwrap(),
                            },
                            amount: count(walking),
                        },
                        CombatAllocation {
                            source: source.source.clone(),
                            target: PlayerTarget::Seat {
                                seat_id: viewer_b(),
                            },
                            amount: count(player),
                        },
                    ],
                },
            },
        );
        assert_eq!(
            decision
                .validate_response(&cmd, viewer_a(), &[viewer_a(), viewer_b()], &[])
                .is_ok(),
            legal
        );
        let result = view.propose(&cmd);
        if !legal {
            assert!(result.is_err());
            assert_eq!(pending, before);
            continue;
        }
        let done = result.unwrap().into_parts().3.into_state();
        assert_eq!(done.execution().life_total(B), Some(&19.into()));
        assert_eq!(
            done.execution()
                .window()
                .cards()
                .get(object(&done, 2))
                .unwrap()
                .zone(),
            ObjectZone::Graveyard(B)
        );
    }
    let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
    let done = view.propose(&fallback).unwrap().into_parts().3.into_state();
    assert_eq!(done.execution().life_total(B), Some(&18.into()));
}

#[test]
fn a_planeswalker_blocking_for_itself_keeps_every_blocker_assignment_reachable() {
    use crate::player_wire::{
        AttackerAssignment, BlockerAssignment, CombatAllocation, PlayerDomain,
    };
    use spellwake_engine::{
        combat::{AttackDeclaration, BlockDeclaration, CombatDamageAssignment},
        damage::DamageRecipient,
        effects::CounterKind,
        turn::{Step, TurnStart},
    };
    // Five power covers both 1/1 blockers but cannot also exhaust eight loyalty.
    let mut walker = Program::creature(None, 1.into(), 1.into(), BTreeSet::new());
    walker.card_types.insert(CardType::Planeswalker);
    walker.printed_loyalty = Some(8.into());
    let seed = seed(vec![
        card(
            1,
            A,
            ObjectDestination::Battlefield { controller: A },
            combat_fixture_program("Haste\nTrample over planeswalkers"),
        ),
        card(
            2,
            B,
            ObjectDestination::Battlefield { controller: B },
            walker,
        ),
        card(
            3,
            B,
            ObjectDestination::Battlefield { controller: B },
            Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
        ),
    ]);
    let game = GameState::initialize_scheduled_with_setup(
        GameId(93),
        context(&seed.creature_vocabulary),
        seed,
        TurnStart {
            number: 3,
            step: Step::DeclareAttackers,
        },
        |game| {
            let permanent = object(game, 2);
            game.seed_permanent_counter(permanent, CounterKind::Loyalty, 8.into())?;
            Ok(())
        },
    )
    .unwrap()
    .into_state();
    let attacker = object(&game, 1);
    let walker = object(&game, 2);
    let blockers = [walker, object(&game, 3)];
    let declared = reply(
        &game,
        |view| PlayerChoice::Attackers {
            assignments: vec![AttackerAssignment {
                band: None,
                attacker: view.issue(NativeReference::Object(attacker)).unwrap(),
                defender: PlayerTarget::Object {
                    handle: view.issue(NativeReference::Object(walker)).unwrap(),
                },
            }],
        },
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker,
            defender: B,
            defending_planeswalker: Some(walker),
        }]),
    );
    let blocking = pass_current(&pass_current(&declared));
    let blocked = reply(
        &blocking,
        |view| PlayerChoice::Blockers {
            assignments: blockers
                .iter()
                .map(|id| BlockerAssignment {
                    blocker: view.issue(NativeReference::Object(*id)).unwrap(),
                    attackers: vec![view.issue(NativeReference::Object(attacker)).unwrap()],
                })
                .collect(),
        },
        DecisionReply::DeclareBlockers(
            blockers
                .iter()
                .map(|id| BlockDeclaration {
                    attacker,
                    blocker: *id,
                })
                .collect(),
        ),
    );
    let pending = pass_current(&pass_current(&blocked));
    let mut view = scope(&pending, viewer_a());
    let snapshot = super::projection::project_test(&mut view).unwrap();
    let decision = &snapshot.decisions[0];
    let PlayerDomain::CombatDamage { sources } = &decision.domain else {
        panic!("damage decision")
    };
    let [source] = sources.as_slice() else {
        panic!("one attacking source")
    };
    assert_eq!(source.targets.len(), 2);
    assert!(source.trample_lethal.is_empty());
    assert!(source.defending_object.is_none());
    let observer = super::projection::project_test(&mut scope(&pending, viewer_b())).unwrap();
    assert!(observer.decisions.is_empty());
    for to_walker in 0_i64..=5 {
        let assignments = blockers
            .into_iter()
            .zip([to_walker, 5 - to_walker])
            .filter(|(_, n)| *n > 0)
            .map(|(id, n)| CombatAllocation {
                source: source.source.clone(),
                target: PlayerTarget::Object {
                    handle: view.issue(NativeReference::Object(id)).unwrap(),
                },
                amount: count(n),
            })
            .collect();
        let cmd = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::CombatDamage { assignments },
            },
        );
        assert!(
            decision
                .validate_response(&cmd, viewer_a(), &[viewer_a(), viewer_b()], &[])
                .is_ok()
        );
        let result = view.propose(&cmd).unwrap();
        let GameCommand::Reply {
            choice: DecisionReply::AssignCombatDamage(rows),
            ..
        } = &result.native_input().command
        else {
            panic!("damage reply")
        };
        for (target, n) in blockers.into_iter().zip([to_walker, 5 - to_walker]) {
            if n > 0 {
                assert!(rows.contains(&CombatDamageAssignment {
                    source: attacker,
                    target: DamageRecipient::Creature(target),
                    amount: n.into()
                }));
            }
        }
        let done = result.into_parts().3.into_state();
        assert_eq!(done.execution().life_total(B), Some(&20.into()));
    }
    let illegal = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::CombatDamage {
                assignments: vec![CombatAllocation {
                    source: source.source.clone(),
                    target: PlayerTarget::Seat {
                        seat_id: viewer_b(),
                    },
                    amount: count(5),
                }],
            },
        },
    );
    assert!(view.propose(&illegal).is_err());
    let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
    assert!(view.propose(&fallback).is_ok());
}

#[test]
fn a_blocked_attacker_can_bypass_all_blockers_without_mixing_incompatible_routes() {
    use crate::player_wire::{
        AttackerAssignment, BlockerAssignment, CombatAllocation, PlayerDomain,
    };
    use spellwake_engine::{
        combat::{AttackDeclaration, BlockDeclaration},
        turn::{Step, TurnStart},
    };
    for trample in [false, true] {
        let attack = if trample { "Haste, trample" } else { "Haste" };
        let program = combat_fixture_program(&format!(
            "{attack}\nYou may have Attacker assign its combat damage as though it weren't blocked."
        ));
        let seed = seed(vec![
            card(
                1,
                A,
                ObjectDestination::Battlefield { controller: A },
                program,
            ),
            card(
                2,
                B,
                ObjectDestination::Battlefield { controller: B },
                Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
            ),
            card(
                3,
                B,
                ObjectDestination::Battlefield { controller: B },
                Program::creature(None, 1.into(), 2.into(), BTreeSet::new()),
            ),
        ]);
        let game = GameState::initialize_scheduled_with_setup(
            GameId(94),
            context(&seed.creature_vocabulary),
            seed,
            TurnStart {
                number: 3,
                step: Step::DeclareAttackers,
            },
            |_| Ok(()),
        )
        .unwrap()
        .into_state();
        let attacker = object(&game, 1);
        let blockers = [object(&game, 2), object(&game, 3)];
        let declared = reply(
            &game,
            |view| PlayerChoice::Attackers {
                assignments: vec![AttackerAssignment {
                    band: None,
                    attacker: view.issue(NativeReference::Object(attacker)).unwrap(),
                    defender: PlayerTarget::Seat {
                        seat_id: viewer_b(),
                    },
                }],
            },
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker,
                defender: B,
                defending_planeswalker: None,
            }]),
        );
        let blocking = pass_current(&pass_current(&declared));
        let blocked = reply(
            &blocking,
            |view| PlayerChoice::Blockers {
                assignments: blockers
                    .iter()
                    .map(|id| BlockerAssignment {
                        blocker: view.issue(NativeReference::Object(*id)).unwrap(),
                        attackers: vec![view.issue(NativeReference::Object(attacker)).unwrap()],
                    })
                    .collect(),
            },
            DecisionReply::DeclareBlockers(
                blockers
                    .iter()
                    .map(|id| BlockDeclaration {
                        attacker,
                        blocker: *id,
                    })
                    .collect(),
            ),
        );
        let pending = pass_current(&pass_current(&blocked));
        let before = pending.clone();
        let mut view = scope(&pending, viewer_a());
        let snapshot = super::projection::project_test(&mut view).unwrap();
        let decision = &snapshot.decisions[0];
        let PlayerDomain::CombatDamage { sources } = &decision.domain else {
            panic!("damage decision")
        };
        let [source] = sources.as_slice() else {
            panic!("one attacking source")
        };
        assert_eq!(source.targets.len(), 3);
        assert!(source.alternative.is_some());
        let observer = super::projection::project_test(&mut scope(&pending, viewer_b())).unwrap();
        assert!(observer.decisions.is_empty());
        let targets = [
            PlayerTarget::Object {
                handle: view.issue(NativeReference::Object(blockers[0])).unwrap(),
            },
            PlayerTarget::Object {
                handle: view.issue(NativeReference::Object(blockers[1])).unwrap(),
            },
            PlayerTarget::Seat {
                seat_id: viewer_b(),
            },
        ];
        for a in 0_i64..=5 {
            for b in 0..=5 - a {
                let player = 5 - a - b;
                let legal = player == 0 || player == 5 || (trample && a >= 1 && b >= 2);
                let assignments = targets
                    .iter()
                    .zip([a, b, player])
                    .filter(|(_, n)| *n > 0)
                    .map(|(target, n)| CombatAllocation {
                        source: source.source.clone(),
                        target: target.clone(),
                        amount: count(n),
                    })
                    .collect();
                let cmd = command(
                    &view,
                    PlayerAction::Choose {
                        decision: decision.decision.clone(),
                        response: PlayerChoice::CombatDamage { assignments },
                    },
                );
                assert_eq!(
                    decision
                        .validate_response(&cmd, viewer_a(), &[viewer_a(), viewer_b()], &[])
                        .is_ok(),
                    legal
                );
                let proposal = view.propose(&cmd);
                assert_eq!(proposal.is_ok(), legal);
                if legal {
                    let done = proposal.unwrap().into_parts().3.into_state();
                    assert_eq!(done.execution().life_total(B), Some(&(20 - player).into()));
                }
                assert_eq!(pending, before);
            }
        }
        let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
        assert!(view.propose(&fallback).is_ok());
    }
}
