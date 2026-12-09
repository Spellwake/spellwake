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
    catalog.insert("lightning bolt".to_owned(), bolt);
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
