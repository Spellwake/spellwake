//! Unit tests for Step 2A wire, zone, prompt, and initialization parity.
use super::*;
use crate::{
    native_game::initial_source::NativeInitialZone,
    player_wire::{
        PlayerAction, PlayerCharacteristics, PlayerChoice, PlayerDomain, PlayerPromptCategory,
        PlayerPromptDomain, PlayerPromptReply, PlayerSnapshot, PlayerZoneKind,
    },
};
use spellwake_contracts::{
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    characteristics::{
        ObjectCharacteristics, StaticAbilityId, StaticContinuousAbility, StaticModifierRule,
    },
    combat::CombatRules,
    effects::{Program, SeedCard},
    game::{GameContext, GameId, OpeningSetup},
    land::LandType,
    mana::ManaCost,
    object_identity::{GameObject, ObjectDestination, ObjectZone},
    occurrence::{ExecutionBindings, WaitingInstance},
    program::{BodyTarget, ExecutableBody, Instruction, ResolvingPlayer},
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::StackEntry,
    token::TokenEntryPreview,
    toolbox::{BindingId, ChoiceCategory, PlayerSelector, PromptChoiceSpec, PromptDomain},
    turn::{Step, TurnStart},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

fn synthetic_vocabulary() -> Arc<CreatureTypeVocabulary> {
    Arc::new(
        CreatureTypeVocabulary::new(
            "wire-parity-test".into(),
            [7u8; 32],
            vec!["Bear".into(), "Bird".into()],
        )
        .unwrap(),
    )
}

fn synthetic_context(vocab: &CreatureTypeVocabulary) -> GameContext {
    GameContext::new(
        "wire-parity-release".into(),
        vocab.rules_revision().to_owned(),
        "wire-parity-snapshot".into(),
        "wire-parity-program".into(),
        "wire-parity-profile".into(),
        vocab.id(),
        NameRules::literal_names().id(),
    )
    .unwrap()
}

struct TestDisplay(GameContext);

impl NativeDisplaySource for TestDisplay {
    fn context(&self) -> &GameContext {
        &self.0
    }
    fn scope(&self) -> NativeDisplayScope {
        NativeDisplayScope::SourceOnly
    }
    fn object(
        &self,
        _object: &GameObject,
        _definition: &Program,
    ) -> Result<NativeObjectDisplay, NativeProjectionError> {
        Ok(NativeObjectDisplay {
            definition_id: None,
            printing_id: None,
            custom_card_revision_id: None,
            characteristics: PlayerCharacteristics {
                name: "Fixture Card".into(),
                type_line: "Card".into(),
                rules_text: String::new(),
                mana_cost: None,
                printed_power: None,
                printed_toughness: None,
                printed_loyalty: None,
                printed_defense: None,
            },
        })
    }
    fn ability(
        &self,
        _object: &GameObject,
        _current: &ObjectCharacteristics,
        _ability: NativeAbilityReference,
    ) -> Result<String, NativeProjectionError> {
        Ok("Ability".into())
    }
    fn stack(
        &self,
        _entry: &StackEntry,
        _body: Option<&ExecutableBody>,
        _bindings: Option<&ExecutionBindings>,
    ) -> Result<String, NativeProjectionError> {
        Ok("Stack Entry".into())
    }
    fn token_preview(&self, _preview: &TokenEntryPreview) -> Result<String, NativeProjectionError> {
        Ok("Token".into())
    }
    fn trigger(&self, _instance: &WaitingInstance) -> Result<String, NativeProjectionError> {
        Ok("Trigger".into())
    }
    fn prevention_attempt(
        &self,
        _attempt: &spellwake_engine::effects::DamageAllocationDomain,
    ) -> Result<String, NativeProjectionError> {
        Ok("Prevention".into())
    }
}

fn synthetic_seed(cards: Vec<SeedCard>, vocab: Arc<CreatureTypeVocabulary>) -> GameSeed {
    let order = cards
        .iter()
        .filter(|card| matches!(card.destination, ObjectDestination::Battlefield { .. }))
        .map(|card| card.card)
        .collect();
    GameSeed::with_uniform_life(
        vec![A, B],
        A,
        cards,
        order,
        vec![],
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        Arc::new(NameRules::literal_names()),
    )
}

fn synthetic_state(cards: Vec<SeedCard>, vocab: Arc<CreatureTypeVocabulary>) -> GameState {
    let seed = synthetic_seed(cards, Arc::clone(&vocab));
    GameState::initialize_scheduled(
        GameId(991),
        synthetic_context(&vocab),
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state()
}

fn project(scope: &mut NativeScope<'_>, vocab: &CreatureTypeVocabulary) -> PlayerSnapshot {
    let display = TestDisplay(synthetic_context(vocab));
    let meta = NativeProjectionMetadata {
        through_event_sequence: 0u64.into(),
        deadline_at: None,
        disclosure: NativeDisclosure::LiveParticipant,
    };
    let projected = scope.project_with_facts(&meta, &display).unwrap();
    projected
        .snapshot()
        .validate(&projected.facts(vocab).unwrap())
        .unwrap();
    projected.into_snapshot()
}

#[test]
fn native_initial_zone_outside_the_game_round_trips_and_seeds_sideboard_zone() {
    let encoded = serde_json::to_string(&NativeInitialZone::OutsideTheGame).unwrap();
    assert_eq!(encoded, "\"outside-the-game\"");
    let decoded: NativeInitialZone = serde_json::from_str(&encoded).unwrap();
    assert!(decoded == NativeInitialZone::OutsideTheGame);

    let vocab = synthetic_vocabulary();
    let state = synthetic_state(
        vec![
            card(
                1,
                A,
                ObjectDestination::OutsideTheGame,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            card(
                2,
                B,
                ObjectDestination::OutsideTheGame,
                Program::land(BTreeSet::from([LandType::Island]), vec![]),
            ),
        ],
        Arc::clone(&vocab),
    );
    assert!(
        state
            .execution()
            .window()
            .cards()
            .iter()
            .any(|c| c.zone() == ObjectZone::OutsideTheGame(A))
    );

    let mut scope = NativeScope::new(&state, binding(&state, viewer_a())).unwrap();
    let snap = project(&mut scope, &vocab);
    assert!(snap.zones.iter().any(|z| {
        z.zone_type() == PlayerZoneKind::OutsideTheGame && z.owner_seat_id() == Some(viewer_a())
    }));
}

#[test]
fn conjure_catalog_and_playing_for_ante_wire_through_opening_candidate() {
    let vocab = synthetic_vocabulary();
    let mut cards = Vec::new();
    for i in 1..=10 {
        cards.push(card(
            i,
            A,
            ObjectDestination::LibraryBottom,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ));
        cards.push(card(
            100 + i,
            B,
            ObjectDestination::LibraryBottom,
            Program::land(BTreeSet::from([LandType::Island]), vec![]),
        ));
    }
    let setup = OpeningSetup {
        seed: synthetic_seed(cards, Arc::clone(&vocab)),
        entropy: EntropyTape::new(vec![1; 64]),
    };
    let mut candidate =
        GameState::initialize_opening(GameId(992), synthetic_context(&vocab), setup).unwrap();
    assert!(!candidate.state().is_playing_for_ante());
    assert!(!candidate.state().has_conjure_program("Lightning Bolt"));

    let mut bolt = Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new());
    bolt.names = ObjectNames::single(EnglishCardName::new("Lightning Bolt".into()).unwrap());
    let mut catalog = BTreeMap::new();
    catalog.insert("lightning bolt".to_owned(), Arc::new(bolt));
    candidate.set_conjure_catalog(Arc::new(catalog));
    assert!(candidate.state().has_conjure_program("Lightning Bolt"));

    let mut custom = Program::creature(Some(ManaCost::free()), 3.into(), 3.into(), BTreeSet::new());
    custom.names = ObjectNames::single(EnglishCardName::new("Custom Conjure".into()).unwrap());
    candidate.register_conjure_program(custom).unwrap();
    assert!(candidate.state().has_conjure_program("Custom Conjure"));

    candidate.set_playing_for_ante(true);
    assert!(candidate.state().is_playing_for_ante());
}

#[test]
fn mulligan_exile_hand_and_draw_projects_encodes_and_executes() {
    let vocab = synthetic_vocabulary();
    let mut powder = Program::artifact(Some(ManaCost::free()), vec![]);
    powder.mulligan_exile_hand_draw = true;

    let mut cards = Vec::new();
    for i in 1..=14 {
        cards.push(card(i, A, ObjectDestination::LibraryBottom, powder.clone()));
        cards.push(card(
            100 + i,
            B,
            ObjectDestination::LibraryBottom,
            Program::land(BTreeSet::from([LandType::Island]), vec![]),
        ));
    }
    let setup = OpeningSetup {
        seed: synthetic_seed(cards, Arc::clone(&vocab)),
        entropy: EntropyTape::new(vec![0; 128]),
    };
    let opening = GameState::initialize_opening(GameId(993), synthetic_context(&vocab), setup)
        .unwrap()
        .into_state();

    let mut scope = NativeScope::new(&opening, binding(&opening, viewer_a())).unwrap();
    let snap = project(&mut scope, &vocab);
    let decision = &snap.decisions[0];
    let PlayerDomain::Options { options, .. } = &decision.domain else {
        panic!("expected mulligan options domain");
    };
    let exile_opt = options
        .iter()
        .find(|opt| opt.label == "Exile hand and draw")
        .expect("expected Exile hand and draw option for Serum Powder hand");

    let cmd = command(
        &scope,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Option {
                option: exile_opt.handle.clone(),
            },
        },
    );
    let prepared = scope.propose(&cmd).unwrap();
    super::input_codec::verify(&scope, &prepared);

    let next = prepared.into_parts().3.into_state();
    let exiled_count = next
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Exile)
        .count();
    assert_eq!(exiled_count, 7);
}

#[test]
fn discard_special_action_round_trips_and_executes_circling_vultures() {
    let vocab = synthetic_vocabulary();
    let mut vultures =
        Program::creature(Some(ManaCost::free()), 3.into(), 2.into(), BTreeSet::new());
    vultures.continuous = Some(StaticContinuousAbility::Modifier {
        id: StaticAbilityId(1),
        rule: StaticModifierRule::DiscardFromHandAnyTimeAsInstant,
    });
    let state = synthetic_state(
        vec![card(1, A, ObjectDestination::Hand, vultures)],
        Arc::clone(&vocab),
    );
    let mut scope = NativeScope::new(&state, binding(&state, viewer_a())).unwrap();
    let hand_obj = object(&state, 1);
    let handle = scope.issue(NativeReference::Object(hand_obj)).unwrap();
    let cmd = command(
        &scope,
        PlayerAction::DiscardSpecialAction { source: handle },
    );

    let json = serde_json::to_value(&cmd.action).unwrap();
    assert_eq!(json["kind"], "discard-special-action");

    let prepared = scope.propose(&cmd).unwrap();
    super::input_codec::verify(&scope, &prepared);

    let next = prepared.into_parts().3.into_state();
    assert!(
        next.execution()
            .window()
            .cards()
            .iter()
            .any(|c| c.zone() == ObjectZone::Graveyard(A))
    );
}

#[test]
fn prompt_choice_text_artist_and_distinct_categories_round_trip() {
    let vocab = synthetic_vocabulary();
    let cases = [
        (
            ChoiceCategory::TabletopHonorSystem,
            PlayerPromptCategory::TabletopHonorSystem,
            PromptDomain::Text {
                prompt: "Say a word".into(),
            },
            PlayerPromptReply::Text {
                value: "Spark".into(),
            },
            None,
        ),
        (
            ChoiceCategory::Subgame,
            PlayerPromptCategory::Subgame,
            PromptDomain::Artist,
            PlayerPromptReply::Text {
                value: "Rebecca Guay".into(),
            },
            None,
        ),
        (
            ChoiceCategory::PhysicalFlip,
            PlayerPromptCategory::PhysicalFlip,
            PromptDomain::ArtistExcluding("Mark Tedin".into()),
            PlayerPromptReply::Text {
                value: "Rebecca Guay".into(),
            },
            Some(PlayerPromptReply::Text {
                value: "mark tedin".into(),
            }),
        ),
    ];

    for (engine_cat, expected_cat, domain, good_reply, bad_reply) in cases {
        let spell = Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain,
                    category: engine_cat,
                    bind_to: BindingId(0),
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: vec![],
                }))],
            ),
        );
        let state = synthetic_state(
            vec![card(1, A, ObjectDestination::Hand, spell)],
            Arc::clone(&vocab),
        );
        let mut cur = state;
        {
            let mut sc = NativeScope::new(&cur, binding(&cur, viewer_a())).unwrap();
            let h = sc.issue(NativeReference::Object(object(&cur, 1))).unwrap();
            let cmd = command(
                &sc,
                PlayerAction::CastUntargeted {
                    source: h,
                    payment: None,
                },
            );
            cur = sc.propose(&cmd).unwrap().into_parts().3.into_state();
        }
        for seat_viewer in [viewer_a(), viewer_b()] {
            let sc = NativeScope::new(&cur, binding(&cur, seat_viewer)).unwrap();
            let cmd = command(&sc, PlayerAction::Pass {});
            cur = sc.propose(&cmd).unwrap().into_parts().3.into_state();
        }

        let mut scope = NativeScope::new(&cur, binding(&cur, viewer_a())).unwrap();
        let snap = project(&mut scope, &vocab);
        assert_eq!(snap.decisions.len(), 1);
        let decision = &snap.decisions[0];
        let PlayerDomain::PromptChoice { category, prompt } = &decision.domain else {
            panic!("expected PromptChoice domain");
        };
        assert_eq!(*category, expected_cat);
        assert!(matches!(
            prompt,
            PlayerPromptDomain::Text { .. }
                | PlayerPromptDomain::Artist
                | PlayerPromptDomain::ArtistExcluding { .. }
        ));

        let roster = [viewer_a(), viewer_b()];
        if let Some(bad) = bad_reply {
            let bad_cmd = command(
                &scope,
                PlayerAction::Choose {
                    decision: decision.decision.clone(),
                    response: PlayerChoice::PromptChoice { reply: bad },
                },
            );
            assert!(
                decision
                    .validate_response(&bad_cmd, viewer_a(), &roster, &[])
                    .is_err()
            );
        }

        let good_cmd = command(
            &scope,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::PromptChoice { reply: good_reply },
            },
        );
        decision
            .validate_response(&good_cmd, viewer_a(), &roster, &[])
            .unwrap();
        let prepared = scope.propose(&good_cmd).unwrap();
        super::input_codec::verify(&scope, &prepared);

        let resolved = prepared.into_parts().3.into_state();
        assert!(resolved.pending_decision().is_none());
    }
}

#[test]
fn ante_and_absolutely_removed_zones_project_when_non_empty_and_codec_round_trips() {
    let vocab = synthetic_vocabulary();

    // When empty, Ante and AbsolutelyRemoved are omitted.
    let empty_state = synthetic_state(vec![], Arc::clone(&vocab));
    let mut empty_scope =
        NativeScope::new(&empty_state, binding(&empty_state, viewer_a())).unwrap();
    let empty_snap = project(&mut empty_scope, &vocab);
    assert!(!empty_snap.zones.iter().any(|z| matches!(
        z.zone_type(),
        PlayerZoneKind::Ante | PlayerZoneKind::AbsolutelyRemoved
    )));

    // When non-empty, both project as shared zones (owner_seat_id == None) and pass validation.
    let populated_state = synthetic_state(
        vec![
            card(
                1,
                A,
                ObjectDestination::Ante,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            card(
                2,
                B,
                ObjectDestination::AbsolutelyRemovedFromTheFreakingGameForever,
                Program::land(BTreeSet::from([LandType::Island]), vec![]),
            ),
        ],
        Arc::clone(&vocab),
    );
    let mut scope =
        NativeScope::new(&populated_state, binding(&populated_state, viewer_a())).unwrap();
    let snap = project(&mut scope, &vocab);
    assert!(
        snap.zones
            .iter()
            .any(|z| z.zone_type() == PlayerZoneKind::Ante && z.owner_seat_id().is_none())
    );
    assert!(snap.zones.iter().any(|z| {
        z.zone_type() == PlayerZoneKind::AbsolutelyRemoved && z.owner_seat_id().is_none()
    }));

    // Verify wire round-trip of the PlayerZoneKind variants.
    for (kind, wire) in [
        (PlayerZoneKind::Ante, "\"ante\""),
        (PlayerZoneKind::AbsolutelyRemoved, "\"absolutely-removed\""),
    ] {
        assert_eq!(serde_json::to_string(&kind).unwrap(), wire);
        assert!(serde_json::from_str::<PlayerZoneKind>(wire).unwrap() == kind);
    }
}

#[test]
fn resolution_mana_color_non_split_projects_round_trips_and_advances() {
    let vocab = synthetic_vocabulary();
    let add_any = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    spellwake_engine::toolbox::PlayerMutation::AddMana(
                        spellwake_engine::program::EffectManaYield::Choice {
                            colors: BTreeSet::from([ManaType::Red, ManaType::Green]),
                            amount: spellwake_engine::program::ValueExpr::Literal(1.into()),
                        },
                    ),
                ),
            ))],
        ),
    );
    let state = synthetic_state(
        vec![card(1, A, ObjectDestination::Hand, add_any)],
        Arc::clone(&vocab),
    );
    let spell_id = state
        .execution()
        .window()
        .cards()
        .iter()
        .next()
        .unwrap()
        .id();
    let cast = state
        .advance(spellwake_engine::game::GameInput {
            basis: state.basis().clone(),
            actor: A,
            command: GameCommand::CastUntargeted {
                spell: spell_id,
                payment: None,
            },
        })
        .unwrap()
        .into_state();
    let p1 = cast
        .advance(spellwake_engine::game::GameInput {
            basis: cast.basis().clone(),
            actor: A,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    let pending_state = p1
        .advance(spellwake_engine::game::GameInput {
            basis: p1.basis().clone(),
            actor: B,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    assert!(matches!(
        pending_state.pending_decision().map(|d| d.frame()),
        Some(spellwake_engine::game::RuleFrame::ResolutionManaColor(_))
    ));
    let mut scope = NativeScope::new(&pending_state, binding(&pending_state, viewer_a())).unwrap();
    let snap = project(&mut scope, &vocab);
    assert_eq!(snap.decisions.len(), 1);
    let fallback = crate::ai_runtime::affordances::fallback_command(&snap)
        .expect("fallback command for ResolutionManaColor");
    let prepared = scope
        .propose(&fallback)
        .expect("propose ResolutionManaColor");
    super::input_codec::verify(&scope, &prepared);
    let next_state = prepared.into_parts().3.into_state();
    assert!(next_state.pending_decision().is_none());
}

#[test]
fn full_stack_bot_vs_bot_soak_projects_compacts_validates_and_round_trips_every_step() {
    let vocab = synthetic_vocabulary();
    let one_green = || ManaCost {
        generic: 0.into(),
        required: BTreeMap::from([(ManaType::Green, 1.into())]),
    };
    let forest = || {
        Program::land(
            BTreeSet::from([LandType::Forest]),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
            }],
        )
    };
    let bear = || Program::creature(Some(one_green()), 2.into(), 2.into(), BTreeSet::new());
    let scry_spell = || {
        Program::sorcery(
            one_green(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::MutatePlayer(Box::new(
                    spellwake_engine::toolbox::MutatePlayerSpec::new(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        spellwake_engine::toolbox::PlayerMutation::LibraryTop(
                            spellwake_engine::toolbox::LibraryTopAction::Scry(
                                spellwake_engine::program::ValueExpr::Literal(2.into()),
                            ),
                        ),
                    ),
                ))],
            ),
        )
    };

    let mut cards = Vec::new();
    let mut cid = 1u64;
    for seat in [A, B] {
        for _ in 0..2 {
            cards.push(card(cid, seat, ObjectDestination::Hand, forest()));
            cid += 1;
        }
        cards.push(card(cid, seat, ObjectDestination::Hand, bear()));
        cid += 1;
        cards.push(card(cid, seat, ObjectDestination::Hand, scry_spell()));
        cid += 1;
        for i in 0..12 {
            let prog = if i % 2 == 0 { forest() } else { bear() };
            cards.push(card(cid, seat, ObjectDestination::LibraryTop, prog));
            cid += 1;
        }
    }

    let mut state = synthetic_state(cards, Arc::clone(&vocab));
    let mut steps_advanced = 0usize;
    let mut lands_played = 0usize;
    let mut spells_cast = 0usize;
    let mut decisions_answered = 0usize;

    for _ in 0..80 {
        if state.outcome().is_some() {
            break;
        }
        let waiting = super::clocks::waiting(&state, &binding(&state, viewer_a())).unwrap();
        let actor_seat_id = match waiting {
            super::clocks::Waiting::Decision(seat) | super::clocks::Waiting::Priority(seat) => seat,
            super::clocks::Waiting::Terminal => break,
            super::clocks::Waiting::Blocked => panic!("unexpected blocked state during soak"),
        };
        let mut scope = NativeScope::new(&state, binding(&state, actor_seat_id)).unwrap();
        let snap = project(&mut scope, &vocab);
        let surface = super::legal_surface::probe_legal_surface(&scope, &snap);
        let affordances =
            crate::ai_runtime::affordances::PriorityAffordances::from_legal_surface(&surface);
        let (compact, _codec) = crate::ai_runtime::compact::compact_prompt_with_affordances(
            &snap,
            &affordances,
            &[],
            None,
        )
        .expect("compact prompt");
        let _schema = crate::ai_runtime::compact::compact_reply_schema_for_snapshot(&snap);
        assert!(!compact.is_empty());

        let cmd = if !snap.decisions.is_empty() {
            decisions_answered += 1;
            crate::ai_runtime::affordances::fallback_command(&snap)
                .expect("fallback_command must answer every projected decision")
        } else if let Some(land_play) = surface
            .basic_actions
            .iter()
            .find(|a| matches!(a, PlayerAction::PlayLand { .. }))
            .cloned()
        {
            lands_played += 1;
            command(&scope, land_play)
        } else if let Some(hand_spell) = surface.castable_hand.first().cloned() {
            let act = PlayerAction::CastUntargeted {
                source: hand_spell,
                payment: None,
            };
            if scope.propose(&command(&scope, act.clone())).is_ok() {
                spells_cast += 1;
                command(&scope, act)
            } else if let Some(mana_act) = surface
                .basic_actions
                .iter()
                .find(|a| matches!(a, PlayerAction::ActivateMana { .. }))
                .cloned()
            {
                command(&scope, mana_act)
            } else {
                crate::ai_runtime::affordances::fallback_command(&snap)
                    .expect("fallback priority pass")
            }
        } else {
            crate::ai_runtime::affordances::fallback_command(&snap).expect("fallback priority pass")
        };

        let prepared = scope
            .propose(&cmd)
            .expect("every projected legal surface / fallback command must propose cleanly");
        super::input_codec::verify(&scope, &prepared);
        state = prepared.into_parts().3.into_state();
        steps_advanced += 1;
    }

    assert!(
        steps_advanced >= 30,
        "soak should advance at least 30 steps"
    );
    assert!(
        lands_played >= 2,
        "soak should play lands via legal surface"
    );
    assert!(
        spells_cast >= 1,
        "soak should cast spells via legal surface"
    );
    assert!(
        decisions_answered >= 2,
        "soak should answer real combat/scry decisions cleanly"
    );
}

#[test]
fn wave7_winter_orb_untap_keep_tapped_projects_constraints_and_bot_never_stalls() {
    let vocab = synthetic_vocabulary();
    let forest = || {
        Program::land(
            BTreeSet::from([LandType::Forest]),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
            }],
        )
    };
    let mut winter_orb = Program::artifact(
        Some(ManaCost {
            generic: 2.into(),
            required: BTreeMap::new(),
        }),
        vec![],
    );
    winter_orb.continuous = Some(StaticContinuousAbility::UntapRule {
        id: StaticAbilityId(1),
        rule: spellwake_engine::characteristics::StaticUntapRule::UntapCap {
            player: spellwake_engine::program::PlayerRelation::AnyParticipant,
            max: 1,
            filter: Box::new(spellwake_engine::program::ObjectFilter::land()),
        },
    });

    let mut state = synthetic_state(
        vec![
            card(
                1,
                B,
                ObjectDestination::Battlefield { controller: B },
                winter_orb,
            ),
            card(
                2,
                A,
                ObjectDestination::Battlefield { controller: A },
                forest(),
            ),
            card(
                3,
                A,
                ObjectDestination::Battlefield { controller: A },
                forest(),
            ),
            card(
                4,
                A,
                ObjectDestination::Battlefield { controller: A },
                forest(),
            ),
            card(5, A, ObjectDestination::LibraryTop, forest()),
            card(6, A, ObjectDestination::LibraryTop, forest()),
            card(7, B, ObjectDestination::LibraryTop, forest()),
            card(8, B, ObjectDestination::LibraryTop, forest()),
        ],
        Arc::clone(&vocab),
    );

    // Tap all 3 of A's Forests before advancing to A's next untap step.
    for cid in [
        spellwake_engine::object_identity::CardId(2),
        spellwake_engine::object_identity::CardId(3),
        spellwake_engine::object_identity::CardId(4),
    ] {
        let oid = state
            .execution()
            .window()
            .cards()
            .iter()
            .find(|c| c.card_id() == Some(cid))
            .unwrap()
            .id();
        state = state
            .advance(spellwake_engine::game::GameInput {
                basis: state.basis().clone(),
                actor: A,
                command: GameCommand::ActivateMana {
                    source: oid,
                    ability: spellwake_engine::mana::ManaAbilityRef::Printed(ManaAbilityId(0)),
                },
            })
            .unwrap()
            .into_state();
    }

    let mut saw_untap_decision = false;
    for _ in 0..160 {
        let waiting = super::clocks::waiting(&state, &binding(&state, viewer_a())).unwrap();
        let actor_seat_id = match waiting {
            super::clocks::Waiting::Decision(seat) | super::clocks::Waiting::Priority(seat) => seat,
            super::clocks::Waiting::Terminal => break,
            super::clocks::Waiting::Blocked => panic!("unexpected blocked state under Winter Orb"),
        };
        let mut scope = NativeScope::new(&state, binding(&state, actor_seat_id)).unwrap();
        let snap = project(&mut scope, &vocab);
        if let Some(dec) = snap.decisions.first()
            && let PlayerDomain::Objects {
                minimum,
                untap_constraints: Some(uc),
                ..
            } = &dec.domain
        {
            saw_untap_decision = true;
            assert_eq!(
                minimum.as_rules_integer(),
                &spellwake_contracts::RulesInteger::from(2),
                "Winter Orb with 3 tapped lands must project tight minimum=2"
            );
            assert_eq!(uc.untap_caps.len(), 1);
            assert_eq!(uc.default_keep_tapped.len(), 2);
            let cmd = crate::ai_runtime::affordances::fallback_command(&snap)
                .expect("fallback_command must answer Winter Orb UntapKeepTapped");
            let prepared = scope
                .propose(&cmd)
                .expect("projected Winter Orb default_keep_tapped must be accepted by engine");
            super::input_codec::verify(&scope, &prepared);
            state = prepared.into_parts().3.into_state();
            assert!(state.pending_decision().is_none());
            break;
        }
        let cmd = crate::ai_runtime::affordances::fallback_command(&snap).expect("fallback");
        let prepared = scope.propose(&cmd).expect("propose");
        super::input_codec::verify(&scope, &prepared);
        state = prepared.into_parts().3.into_state();
    }
    assert!(
        saw_untap_decision,
        "Winter Orb must project UntapKeepTapped with PlayerUntapConstraints"
    );
}

#[test]
fn wave7_b1_special_actions_wire_codec_and_legal_surface_parity() {
    let vocab = synthetic_vocabulary();
    let h1 = crate::player_wire::PlayerHandle::try_from("n1.101".to_owned()).unwrap();
    let h2 = crate::player_wire::PlayerHandle::try_from("n1.102".to_owned()).unwrap();

    // 1. JSON round-trip + PlayerAction::valid() for all 4 B1 special actions
    for action in [
        PlayerAction::PayToIgnoreStatic {
            source: h1.clone(),
            ability: 7,
            payment: None,
        },
        PlayerAction::RevealCompanion { card: h1.clone() },
        PlayerAction::CompanionPutIntoHand {
            card: h1.clone(),
            payment: None,
        },
        PlayerAction::Augment {
            source: h1.clone(),
            host: h2.clone(),
            payment: None,
        },
    ] {
        let cmd = crate::player_wire::PlayerCommand {
            request_id: Uuid::from_u128(101),
            basis: crate::player_wire::PlayerBasis {
                game_id: Uuid::from_u128(202),
                context_id: Uuid::from_u128(303),
                epoch: crate::player_wire::NativeRevision::from(1u64),
                revision: crate::player_wire::NativeRevision::from(1u64),
            },
            action: action.clone(),
        };
        assert!(
            cmd.validate().is_ok(),
            "B1 action must pass PlayerCommand::validate()"
        );
        let json = serde_json::to_string(&cmd).unwrap();
        let decoded: crate::player_wire::PlayerCommand = serde_json::from_str(&json).unwrap();
        assert!(decoded.action == action);
    }

    // 2. Live legal_surface probe surfaces, proposes, and verifies PayToIgnoreStatic (Leonin Arbiter)
    let mut arbiter = Program::creature(
        Some(ManaCost {
            generic: 1.into(),
            required: BTreeMap::from([(ManaType::White, 1.into())]),
        }),
        2.into(),
        2.into(),
        BTreeSet::new(),
    );
    arbiter.continuous = Some(StaticContinuousAbility::IgnorableStatic {
        id: StaticAbilityId(42),
        payer: spellwake_engine::program::PlayerRelation::AnyParticipant,
        cost: Box::new(spellwake_engine::activated::ExtraActivationCost::PayMana(
            ManaCost::generic(2.into()),
        )),
        inner: vec![],
    });
    let forest = || {
        Program::land(
            BTreeSet::from([LandType::Forest]),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
            }],
        )
    };
    let state = synthetic_state(
        vec![
            card(
                1,
                B,
                ObjectDestination::Battlefield { controller: B },
                arbiter,
            ),
            card(
                2,
                A,
                ObjectDestination::Battlefield { controller: A },
                forest(),
            ),
            card(
                3,
                A,
                ObjectDestination::Battlefield { controller: A },
                forest(),
            ),
        ],
        Arc::clone(&vocab),
    );
    let mut scope = NativeScope::new(&state, binding(&state, viewer_a())).unwrap();
    let snap = project(&mut scope, &vocab);
    let surface = super::legal_surface::probe_legal_surface(&scope, &snap);
    let pay_action = surface
        .special_actions
        .iter()
        .find(|a| matches!(a, PlayerAction::PayToIgnoreStatic { ability: 42, .. }))
        .cloned()
        .expect(
            "probe_legal_surface must surface PayToIgnoreStatic when player has mana to pay {2}",
        );
    // Tap both Forests first so the proposed PayToIgnoreStatic executes cleanly through propose + input_codec::verify.
    let mut cur_state = state;
    for _ in 0..2 {
        let mut s = NativeScope::new(&cur_state, binding(&cur_state, viewer_a())).unwrap();
        let sn = project(&mut s, &vocab);
        let surf = super::legal_surface::probe_legal_surface(&s, &sn);
        let tap_forest = surf
            .basic_actions
            .iter()
            .find(|a| matches!(a, PlayerAction::ActivateMana { .. }))
            .cloned()
            .expect("tap forest");
        let prep = s.propose(&command(&s, tap_forest)).expect("tap forest");
        super::input_codec::verify(&s, &prep);
        cur_state = prep.into_parts().3.into_state();
    }
    let mut s_pay = NativeScope::new(&cur_state, binding(&cur_state, viewer_a())).unwrap();
    let sn_pay = project(&mut s_pay, &vocab);
    let surf_pay = super::legal_surface::probe_legal_surface(&s_pay, &sn_pay);
    let exec_pay = surf_pay
        .special_actions
        .iter()
        .find(|a| matches!(a, PlayerAction::PayToIgnoreStatic { ability: 42, .. }))
        .cloned()
        .unwrap_or(pay_action);
    let prep_pay = s_pay
        .propose(&command(&s_pay, exec_pay))
        .expect("PayToIgnoreStatic must execute cleanly once mana is floating");
    super::input_codec::verify(&s_pay, &prep_pay);
    let schema = crate::ai_runtime::compact::compact_reply_schema_for_snapshot(&snap);
    let schema_str = serde_json::to_string(&schema).unwrap();
    for kind in [
        "pay-to-ignore-static",
        "reveal-companion",
        "companion-put-into-hand",
        "augment",
    ] {
        assert!(
            schema_str.contains(kind),
            "compact schema must include B1 action kind '{kind}'"
        );
    }
}

#[test]
fn wave7_four_player_commander_multi_archetype_full_stack_soak() {
    let vocab = synthetic_vocabulary();
    let seat_c = spellwake_engine::priority::SeatId(2);
    let seat_d = spellwake_engine::priority::SeatId(3);
    let viewer_c = Uuid::from_u128(1030);
    let viewer_d = Uuid::from_u128(1040);
    let seats = [A, B, seat_c, seat_d];
    let binding_4p = |state: &GameState, viewer: Uuid| {
        NativeBinding::new(
            context_id(),
            state.basis().clone(),
            vec![
                NativeSeatBinding {
                    seat_id: viewer_a(),
                    native_seat: A,
                },
                NativeSeatBinding {
                    seat_id: viewer_b(),
                    native_seat: B,
                },
                NativeSeatBinding {
                    seat_id: viewer_c,
                    native_seat: seat_c,
                },
                NativeSeatBinding {
                    seat_id: viewer_d,
                    native_seat: seat_d,
                },
            ],
            viewer,
        )
        .unwrap()
    };

    let one_color = |mt: ManaType| ManaCost {
        generic: 0.into(),
        required: BTreeMap::from([(mt, 1.into())]),
    };
    let land = |lt: LandType, mt: ManaType| {
        Program::land(
            BTreeSet::from([lt]),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed(BTreeMap::from([(mt, 1.into())])),
            }],
        )
    };
    let bear =
        |mt: ManaType| Program::creature(Some(one_color(mt)), 2.into(), 2.into(), BTreeSet::new());
    let scry_draw = |mt: ManaType| {
        Program::sorcery(
            one_color(mt),
            ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::MutatePlayer(Box::new(
                        spellwake_engine::toolbox::MutatePlayerSpec::new(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            spellwake_engine::toolbox::PlayerMutation::LibraryTop(
                                spellwake_engine::toolbox::LibraryTopAction::Scry(
                                    spellwake_engine::program::ValueExpr::Literal(2.into()),
                                ),
                            ),
                        ),
                    )),
                    Instruction::DrawCards(Box::new(
                        spellwake_engine::toolbox::DrawCardsSpec::simple(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            spellwake_engine::program::ValueExpr::Literal(1.into()),
                        ),
                    )),
                ],
            ),
        )
    };
    let mut winter_orb = Program::artifact(
        Some(ManaCost {
            generic: 2.into(),
            required: BTreeMap::new(),
        }),
        vec![],
    );
    winter_orb.continuous = Some(StaticContinuousAbility::UntapRule {
        id: StaticAbilityId(1),
        rule: spellwake_engine::characteristics::StaticUntapRule::UntapCap {
            player: spellwake_engine::program::PlayerRelation::AnyParticipant,
            max: 1,
            filter: Box::new(spellwake_engine::program::ObjectFilter::land()),
        },
    });

    let archetypes = [
        (A, LandType::Forest, ManaType::Green),
        (B, LandType::Island, ManaType::Blue),
        (seat_c, LandType::Swamp, ManaType::Black),
        (seat_d, LandType::Mountain, ManaType::Red),
    ];
    let mut cards = Vec::new();
    let mut cid = 1u64;
    // Seed Winter Orb on Seat A's battlefield so every player's untap step exercises B2 UntapKeepTapped!
    cards.push(card(
        cid,
        A,
        ObjectDestination::Battlefield { controller: A },
        winter_orb,
    ));
    cid += 1;
    for (seat, lt, mt) in archetypes {
        for _ in 0..2 {
            cards.push(card(
                cid,
                seat,
                ObjectDestination::Battlefield { controller: seat },
                land(lt, mt),
            ));
            cid += 1;
        }
        cards.push(card(cid, seat, ObjectDestination::Hand, land(lt, mt)));
        cid += 1;
        cards.push(card(cid, seat, ObjectDestination::Hand, bear(mt)));
        cid += 1;
        cards.push(card(cid, seat, ObjectDestination::Hand, scry_draw(mt)));
        cid += 1;
        for i in 0..12 {
            let prog = if i % 2 == 0 { land(lt, mt) } else { bear(mt) };
            cards.push(card(cid, seat, ObjectDestination::LibraryTop, prog));
            cid += 1;
        }
    }

    let order: Vec<spellwake_engine::object_identity::CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats.to_vec(),
        A,
        cards,
        order,
        vec![],
        40.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    let mut state = GameState::initialize_scheduled(
        GameId(997),
        synthetic_context(&vocab),
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();

    let mut seats_acted = BTreeSet::new();
    let mut steps_advanced = 0usize;
    let mut spells_cast = 0usize;
    let mut decisions_answered = 0usize;
    let mut untap_decisions_answered = 0usize;

    for _ in 0..360 {
        if state.outcome().is_some()
            || (seats_acted.len() == 4
                && steps_advanced >= 80
                && spells_cast >= 4
                && decisions_answered >= 4
                && untap_decisions_answered >= 1)
        {
            break;
        }
        let waiting = super::clocks::waiting(&state, &binding_4p(&state, viewer_a())).unwrap();
        let actor_seat_id = match waiting {
            super::clocks::Waiting::Decision(seat) | super::clocks::Waiting::Priority(seat) => seat,
            super::clocks::Waiting::Terminal => break,
            super::clocks::Waiting::Blocked => {
                panic!("unexpected blocked state during 4P Commander soak")
            }
        };
        seats_acted.insert(actor_seat_id);
        let mut scope = NativeScope::new(&state, binding_4p(&state, actor_seat_id)).unwrap();
        let snap = project(&mut scope, &vocab);
        let surface = super::legal_surface::probe_legal_surface(&scope, &snap);
        let affordances =
            crate::ai_runtime::affordances::PriorityAffordances::from_legal_surface(&surface);
        let (compact, _codec) = crate::ai_runtime::compact::compact_prompt_with_affordances(
            &snap,
            &affordances,
            &[],
            None,
        )
        .expect("compact prompt");
        assert!(!compact.is_empty());

        let cmd = if let Some(dec) = snap.decisions.first() {
            decisions_answered += 1;
            if matches!(
                &dec.domain,
                PlayerDomain::Objects {
                    untap_constraints: Some(_),
                    ..
                }
            ) {
                untap_decisions_answered += 1;
            }
            crate::ai_runtime::affordances::fallback_command(&snap)
                .expect("fallback_command must answer every 4P decision including Winter Orb")
        } else if let Some(land_play) = surface
            .basic_actions
            .iter()
            .find(|a| matches!(a, PlayerAction::PlayLand { .. }))
            .cloned()
        {
            command(&scope, land_play)
        } else if let Some(hand_spell) = surface.castable_hand.first().cloned() {
            let act = PlayerAction::CastUntargeted {
                source: hand_spell,
                payment: None,
            };
            if scope.propose(&command(&scope, act.clone())).is_ok() {
                spells_cast += 1;
                command(&scope, act)
            } else if let Some(mana_act) = surface
                .basic_actions
                .iter()
                .find(|a| matches!(a, PlayerAction::ActivateMana { .. }))
                .cloned()
            {
                command(&scope, mana_act)
            } else {
                crate::ai_runtime::affordances::fallback_command(&snap).expect("pass")
            }
        } else {
            crate::ai_runtime::affordances::fallback_command(&snap).expect("pass")
        };

        let prepared = scope
            .propose(&cmd)
            .expect("every projected legal surface / fallback command in 4P soak must succeed");
        super::input_codec::verify(&scope, &prepared);
        state = prepared.into_parts().3.into_state();
        steps_advanced += 1;
    }

    assert_eq!(seats_acted.len(), 4, "all 4 Commander seats must act");
    assert!(steps_advanced >= 80, "4P soak should advance >= 80 steps");
    assert!(spells_cast >= 4, "4P soak should cast spells across seats");
    assert!(
        decisions_answered >= 4,
        "4P soak should answer scry/combat/untap decisions"
    );
    assert!(
        untap_decisions_answered >= 1,
        "4P soak with Winter Orb must exercise and resolve UntapKeepTapped cleanly"
    );
}
