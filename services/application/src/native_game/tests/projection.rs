//! Explicit synthetic display facts over genuine-vocabulary native mechanisms.
//! These descriptions are not source/catalogue/card qualification.
use super::*;
use crate::{amount::Amount, player_wire::*};
use spellwake_engine::{
    characteristics::ObjectCharacteristics,
    object_identity::{CardId, GameObject, ObjectZone},
    occurrence::{ExecutionBindings, WaitingInstance},
    program::{ExecutableBody, Program},
    stack_window::StackEntry,
    token::TokenEntryPreview,
};
use std::{cell::RefCell, io::Write, sync::Mutex};
mod ability_wording;
mod cascade;
mod face_down;
mod madness;
mod mana_choices;
mod mutate;
mod ninja;
mod stored_view;

// Test-only call recorder enum; keeping variants unboxed simplifies test assertions.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, PartialEq, Eq)]
enum DisplayCall {
    Object(GameObject, Program),
    Ability(GameObject, ObjectCharacteristics, NativeAbilityReference),
    Stack(
        StackEntry,
        Option<ExecutableBody>,
        Option<ExecutionBindings>,
    ),
    Token(TokenEntryPreview),
    Trigger(WaitingInstance),
    Prevention(spellwake_engine::effects::DamageAllocationDomain),
}
struct Display {
    context: spellwake_engine::game::GameContext,
    seen: RefCell<Vec<Option<CardId>>>,
    calls: RefCell<Vec<DisplayCall>>,
    invalid_uuid: bool,
    invalid_text: bool,
    fail_labels: bool,
    scope: NativeDisplayScope,
    selected_identity: bool,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            context: context(&vocabulary()),
            seen: RefCell::new(vec![]),
            calls: RefCell::new(vec![]),
            invalid_uuid: false,
            invalid_text: false,
            fail_labels: false,
            scope: NativeDisplayScope::SourceOnly,
            selected_identity: false,
        }
    }
}
impl NativeDisplaySource for Display {
    fn scope(&self) -> NativeDisplayScope {
        self.scope
    }
    fn context(&self) -> &spellwake_engine::game::GameContext {
        &self.context
    }
    fn object(
        &self,
        object: &GameObject,
        definition: &Program,
    ) -> Result<NativeObjectDisplay, NativeProjectionError> {
        self.calls
            .borrow_mut()
            .push(DisplayCall::Object(object.clone(), definition.clone()));
        self.seen.borrow_mut().push(object.card_id());
        Ok(NativeObjectDisplay {
            definition_id: if self.invalid_uuid {
                Some(Uuid::nil())
            } else {
                self.selected_identity.then_some(Uuid::from_u128(17))
            },
            printing_id: None,
            custom_card_revision_id: None,
            characteristics: PlayerCharacteristics {
                name: if self.invalid_text {
                    "invalid\0display".into()
                } else {
                    "Literal mechanism fixture".into()
                },
                type_line: "Explicit synthetic description".into(),
                rules_text: "Not a qualified card definition".into(),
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
        object: &GameObject,
        current: &ObjectCharacteristics,
        ability: NativeAbilityReference,
    ) -> Result<String, NativeProjectionError> {
        self.calls.borrow_mut().push(DisplayCall::Ability(
            object.clone(),
            current.clone(),
            ability,
        ));
        if self.fail_labels {
            Err(NativeProjectionError::MissingDisplay)
        } else {
            Ok("Literal ability description".into())
        }
    }
    fn stack(
        &self,
        entry: &StackEntry,
        body: Option<&ExecutableBody>,
        bindings: Option<&ExecutionBindings>,
    ) -> Result<String, NativeProjectionError> {
        self.calls.borrow_mut().push(DisplayCall::Stack(
            entry.clone(),
            body.cloned(),
            bindings.cloned(),
        ));
        Ok("Literal stack description".into())
    }
    fn token_preview(&self, preview: &TokenEntryPreview) -> Result<String, NativeProjectionError> {
        self.calls
            .borrow_mut()
            .push(DisplayCall::Token(preview.clone()));
        Ok("Literal token preview".into())
    }
    fn trigger(&self, instance: &WaitingInstance) -> Result<String, NativeProjectionError> {
        self.calls
            .borrow_mut()
            .push(DisplayCall::Trigger(instance.clone()));
        Ok("Literal trigger description".into())
    }
    fn prevention_attempt(
        &self,
        attempt: &spellwake_engine::effects::DamageAllocationDomain,
    ) -> Result<String, NativeProjectionError> {
        self.calls
            .borrow_mut()
            .push(DisplayCall::Prevention(attempt.clone()));
        Ok("Literal public damage-source description".into())
    }
}
fn metadata() -> NativeProjectionMetadata {
    NativeProjectionMetadata {
        through_event_sequence: Amount::from(0u64),
        deadline_at: None,
        disclosure: NativeDisclosure::LiveParticipant,
    }
}
#[test]
#[ignore = "requires genuine vocabulary for the spectator disclosure projection"]
fn spectator_seat_has_no_private_knowledge_or_commands() {
    use crate::native_game::projection::SpectatorHands;
    let land = || Program::land(BTreeSet::from([LandType::Island]), vec![]);
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, land()),
        card(2, B, ObjectDestination::Hand, land()),
        card(3, A, ObjectDestination::LibraryBottom, land()),
        card(4, B, ObjectDestination::LibraryBottom, land()),
        card(
            5,
            A,
            ObjectDestination::Battlefield { controller: A },
            land(),
        ),
    ]);
    for seat in [viewer_a(), viewer_b()] {
        for (hands, visible) in [(SpectatorHands::Hidden, 1), (SpectatorHands::Revealed, 3)] {
            let display = Display::default();
            let snapshot = scope(&source, seat)
                .project_spectator(Amount::from(0u64), &display, hands)
                .unwrap();
            assert_eq!(snapshot.visible_objects.len(), visible);
            assert_eq!(display.seen.borrow().len(), visible);
            assert!(snapshot.decisions.is_empty());
            assert!(snapshot.cast_offers.is_none() && snapshot.land_play_offers.is_none());
            assert_eq!(
                snapshot
                    .zones
                    .iter()
                    .filter(|zone| matches!(
                        zone,
                        PlayerZone::Hidden {
                            zone_type: PlayerZoneKind::Hand,
                            ..
                        }
                    ))
                    .count(),
                if hands == SpectatorHands::Hidden {
                    2
                } else {
                    0
                }
            );
            assert_eq!(
                snapshot
                    .zones
                    .iter()
                    .filter(|zone| matches!(
                        zone,
                        PlayerZone::Hidden {
                            zone_type: PlayerZoneKind::Library,
                            ..
                        }
                    ))
                    .count(),
                2
            );
        }
    }
}

#[test]
#[ignore = "requires genuine vocabulary; independent projection metadata, not source/card qualification"]
fn projection_keeps_actual_facts_separate_from_candidate_values() {
    let source = main_state(vec![card(
        1,
        A,
        ObjectDestination::Hand,
        Program::land(BTreeSet::from([LandType::Island]), vec![]),
    )]);
    let mut scope = scope(&source, viewer_a());
    let projected = scope
        .project_with_facts(&metadata(), &Display::default())
        .unwrap();
    let facts = projected
        .facts(source.execution().creature_vocabulary())
        .unwrap();
    projected.snapshot().validate(&facts).unwrap();
    assert!(!facts.authorized_full_disclosure);
    assert!(
        facts
            .known_identities
            .contains(&projected.snapshot().visible_objects[0].handle)
    );
    let mut candidate = projected.snapshot().clone();
    candidate.visible_objects[0].identity = PlayerObjectIdentity::Concealed {};
    assert!(candidate.validate(&facts).is_err());
    let foreign = spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
        "foreign-shape-control".to_owned(),
        [0; 32],
        vec!["Elf".to_owned()],
    )
    .unwrap();
    assert!(matches!(
        projected.facts(&foreign),
        Err(NativeProjectionError::InvalidMetadata)
    ));
}
#[test]
#[ignore = "requires genuine vocabulary; display scope mechanism, not source qualification"]
fn display_physical_identity_is_scoped_to_exact_game_and_context_atomically() {
    let source = state(vec![card(
        1,
        A,
        ObjectDestination::Hand,
        Program::artifact(None, vec![]),
    )]);
    let before = source.clone();
    let mut view = scope(&source, viewer_a());
    let references = view.references.clone();
    let handles = view.used_handles.clone();
    let game_id = view.basis().game_id;
    let context_id = view.basis().context_id;
    for declared in [
        NativeDisplayScope::Game {
            game_id: Uuid::from_u128(game_id.as_u128() ^ 1),
            context_id,
        },
        NativeDisplayScope::Game {
            game_id,
            context_id: Uuid::from_u128(context_id.as_u128() ^ 1),
        },
    ] {
        let foreign = Display {
            scope: declared,
            selected_identity: true,
            ..Display::default()
        };
        assert!(matches!(
            view.project(&metadata(), &foreign),
            Err(NativeProjectionError::InvalidMetadata)
        ));
        assert!(foreign.calls.borrow().is_empty());
        assert!(view.references == references);
        assert!(view.used_handles == handles);
    }
    let unscoped = Display {
        selected_identity: true,
        ..Display::default()
    };
    assert!(matches!(
        view.project(&metadata(), &unscoped),
        Err(NativeProjectionError::InvalidMetadata)
    ));
    assert!(view.references == references);
    assert!(view.used_handles == handles);
    let exact = Display {
        scope: NativeDisplayScope::Game {
            game_id,
            context_id,
        },
        selected_identity: true,
        ..Display::default()
    };
    let snapshot = view.project(&metadata(), &exact).unwrap();
    assert!(snapshot.visible_objects.iter().any(|object| matches!(
        object.identity,
        PlayerObjectIdentity::Known {
            definition_id: Some(id), ..
        } if id == Uuid::from_u128(17)
    )));
    assert_eq!(source, before);
}
#[test]
#[ignore = "requires explicit genuine vocabulary; terminal projection composition only"]
fn conceded_game_projects_root_loser_and_clears_retained_priority() {
    let source = main_state(vec![]);
    let before = source.clone();
    let mut live = scope(&source, viewer_a());
    let live_snapshot = live.project(&metadata(), &Display::default()).unwrap();
    assert_eq!(
        live_snapshot.turn.as_ref().unwrap().priority_seat_ids,
        vec![viewer_a()]
    );
    for viewer in [viewer_a(), viewer_b()] {
        let view = scope(&source, viewer);
        let accepted = view
            .propose(&command(&view, PlayerAction::Concede {}))
            .unwrap();
        let terminal = accepted.candidate().state();
        let mut observer = scope(terminal, viewer);
        let mut completed = metadata();
        completed.disclosure = NativeDisclosure::CompletedParticipant;
        let snapshot = observer.project(&completed, &Display::default()).unwrap();
        assert!(snapshot.turn.as_ref().unwrap().priority_seat_ids.is_empty());
        assert!(snapshot.decisions.is_empty());
        for seat in &snapshot.players {
            assert_eq!(seat.eliminated, seat.seat_id == viewer);
        }
        assert_eq!(source, before);
    }
}
static CAPTURE: Mutex<()> = Mutex::new(());
fn capture(snapshot: &PlayerSnapshot) {
    if let Some(path) = std::env::var_os("SPELLWAKE_NATIVE_VIEW_CAPTURE") {
        let _guard = CAPTURE.lock().unwrap();
        let mut bytes = serde_json::to_vec(snapshot).unwrap();
        bytes.push(b'\n');
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        file.write_all(&bytes).unwrap();
    }
}
pub(super) fn project_test(
    view: &mut NativeScope<'_>,
) -> Result<PlayerSnapshot, NativeProjectionError> {
    let display = Display::default();
    view.project(&metadata(), &display)
}

pub(super) fn verify_view(view: &mut NativeScope<'_>, original: Option<&PlayerCommand>) {
    let source = view.source;
    let before = source.clone();
    let display = Display::default();
    let snapshot = view.project(&metadata(), &display).unwrap();
    assert_display_trace(&snapshot, view, &display);
    assert_eq!(snapshot.basis, *view.basis());
    assert_eq!(snapshot.viewer_seat_id, view.viewer_seat_id());
    if let Some(command) = original
        && matches!(command.action, PlayerAction::Choose { .. })
    {
        assert_eq!(snapshot.decisions.len(), 1);
        snapshot.decisions[0]
            .validate_response(
                command,
                view.viewer_seat_id(),
                &[viewer_a(), viewer_b()],
                &[],
            )
            .unwrap();
    }
    let mut revealed_by_decision: BTreeSet<_> = source
        .search_reveals()
        .into_iter()
        .chain(source.cascade_reveals())
        .chain(source.face_down_reveals())
        .map(|(obj, _)| obj.id())
        .collect();
    if let Some(pending) = source
        .pending_decision()
        .filter(|pending| pending.chooser() == view.binding.actor)
        && let spellwake_engine::game::RuleFrame::RevealedPiles(frame) = pending.frame()
    {
        use spellwake_engine::effects::PileChoice;
        match frame.choice() {
            PileChoice::Divide(ids)
            | PileChoice::BottomOrder(ids)
            | PileChoice::GraveyardOrder(ids) => {
                revealed_by_decision.extend(ids.iter().copied());
            }
            PileChoice::Take { first, second } => {
                revealed_by_decision.extend(first.iter().copied());
                revealed_by_decision.extend(second.iter().copied());
            }
        }
    }
    let hidden: BTreeSet<_> = source
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|object| {
            !revealed_by_decision.contains(&object.id())
                && (matches!(object.zone(), ObjectZone::Library(_))
                    || matches!(object.zone(),ObjectZone::Hand(seat) if seat!=view.binding.actor && !source.execution().revealed_by_ninjutsu(object.id())))
        })
        .map(GameObject::id)
        .collect();
    for (_, reference) in &view.references {
        if let NativeReference::Object(id) = reference {
            assert!(
                !hidden.contains(id),
                "hidden object issued by projected view"
            );
        }
    }
    let hidden_cards: BTreeSet<_> = hidden
        .iter()
        .filter_map(|id| {
            source
                .execution()
                .window()
                .cards()
                .get(*id)
                .and_then(GameObject::card_id)
        })
        .collect();
    assert!(
        display
            .seen
            .borrow()
            .iter()
            .flatten()
            .all(|id| !hidden_cards.contains(id)),
        "hidden card leaked: seen={:?}, hidden_cards={:?}, revealed_by_decision={:?}, pending={:?}",
        display.seen.borrow(),
        hidden_cards,
        revealed_by_decision,
        source.pending_decision().map(|d| (d.chooser(), d.frame()))
    );
    assert_eq!(source, &before);
    capture(&snapshot);
    let observer = if view.viewer_seat_id() == viewer_a() {
        viewer_b()
    } else {
        viewer_a()
    };
    let mut other = scope(source, observer);
    let observer_display = Display::default();
    let observed = other.project(&metadata(), &observer_display).unwrap();
    assert_display_trace(&observed, &other, &observer_display);
    if source
        .pending_decision()
        .is_some_and(|pending| pending.chooser() != other.binding.actor)
    {
        assert!(observed.decisions.is_empty());
    }
    capture(&observed);
}

#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; actual snapshot mechanisms, not card qualification"]
fn projection_visibility_metadata_and_registry_failures_preserve_source() {
    let mut cards = vec![];
    for (id, owner, destination) in [
        (1, A, ObjectDestination::Hand),
        (2, B, ObjectDestination::Hand),
        (3, A, ObjectDestination::LibraryBottom),
        (4, B, ObjectDestination::LibraryBottom),
        (5, A, ObjectDestination::Graveyard),
        (6, B, ObjectDestination::Battlefield { controller: B }),
        (7, A, ObjectDestination::Graveyard),
    ] {
        cards.push(card(
            id,
            owner,
            destination,
            Program::artifact(None, vec![]),
        ));
    }
    let source = state(cards);
    let before = source.clone();
    let mut view = scope(&source, viewer_a());
    let original = view.references.clone();
    let c = &source.basis().context;
    let foreign = Display {
        context: spellwake_engine::game::GameContext::new(
            "foreign-display-release".into(),
            c.rules().into(),
            c.catalogue().into(),
            c.programs().into(),
            c.profile().into(),
            c.creature_vocabulary_id(),
            c.name_rules_id(),
        )
        .unwrap(),
        ..Display::default()
    };
    assert!(matches!(
        view.project(&metadata(), &foreign),
        Err(NativeProjectionError::InvalidMetadata)
    ));
    assert!(view.references == original);
    assert!(foreign.seen.borrow().is_empty());

    let mut invalid = metadata();
    invalid.deadline_at = Some("not-a-time".into());
    assert!(matches!(
        view.project(&invalid, &Display::default()),
        Err(NativeProjectionError::InvalidMetadata)
    ));
    assert!(view.references == original);
    let mut disclosure = metadata();
    disclosure.disclosure = NativeDisclosure::CompletedParticipant;
    assert!(matches!(
        view.project(&disclosure, &Display::default()),
        Err(NativeProjectionError::NotCompleted)
    ));
    assert!(view.references == original);
    let invalid = Display {
        invalid_uuid: true,
        ..Display::default()
    };
    assert!(matches!(
        view.project(&metadata(), &invalid),
        Err(NativeProjectionError::InvalidMetadata)
    ));
    assert!(view.references == original);
    let display = Display::default();
    let snapshot = view.project(&metadata(), &display).unwrap();
    assert_eq!(
        display
            .seen
            .borrow()
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            Some(CardId(1)),
            Some(CardId(5)),
            Some(CardId(6)),
            Some(CardId(7))
        ])
    );
    assert_eq!(snapshot.visible_objects.len(), 4);
    assert_eq!(snapshot.zones.len(), 10);
    let grave = snapshot
        .zones
        .iter()
        .find(|zone| {
            zone.zone_type() == PlayerZoneKind::Graveyard
                && zone.owner_seat_id() == Some(viewer_a())
        })
        .unwrap();
    assert!(grave.order_known());
    let ordered = source
        .execution()
        .window()
        .cards()
        .graveyard(A)
        .iter()
        .map(|id| view.issue(NativeReference::Object(*id)).unwrap())
        .collect::<Vec<_>>();
    assert!(grave.objects() == ordered);

    for (kind, owner, hidden) in [
        (PlayerZoneKind::Hand, viewer_a(), false),
        (PlayerZoneKind::Hand, viewer_b(), true),
        (PlayerZoneKind::Library, viewer_a(), true),
        (PlayerZoneKind::Library, viewer_b(), true),
    ] {
        let zone = snapshot
            .zones
            .iter()
            .find(|zone| zone.zone_type() == kind && zone.owner_seat_id() == Some(owner))
            .unwrap();
        assert_eq!(matches!(zone, PlayerZone::Hidden { .. }), hidden);
    }
    assert_eq!(source, before);
    capture(&snapshot);
    // Every new typed zone handle is unusable as a physical card command.
    let zone = snapshot.zones[0].handle().clone();
    assert!(matches!(
        view.propose(&command(&view, PlayerAction::PlayLand { source: zone })),
        Err(NativeBridgeError::WrongReferenceKind)
    ));
}

#[test]
fn projection_error_preserves_private_cause_without_formatting_it() {
    let error = NativeProjectionError::metadata(std::io::Error::other("private provider detail"));
    assert!(!error.to_string().contains("private"));
    assert!(!format!("{error:?}").contains("private"));
    assert_eq!(
        std::error::Error::source(&error).unwrap().to_string(),
        "private provider detail"
    );
}
#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; actual snapshot mechanisms, not card qualification"]
fn projection_exact_resources_turn_terminal_disclosure_and_ability_failure() {
    use spellwake_engine::{
        mana::FloatingMana,
        setup::StartingLife,
        turn::{Step, TurnStart},
    };
    let huge = crate::player_wire::RulesInteger::try_from(
        "184467440737095516170000000000000000000".to_owned(),
    )
    .unwrap();
    let mut input = seed(vec![
        card(
            1,
            A,
            ObjectDestination::Battlefield { controller: A },
            Program::creature(None, (-3).into(), huge.clone(), BTreeSet::new()),
        ),
        card(
            2,
            A,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ),
        card(
            3,
            B,
            ObjectDestination::Hand,
            Program::artifact(None, vec![]),
        ),
    ]);
    input.life = vec![
        StartingLife {
            player: A,
            total: huge.clone(),
        },
        StartingLife {
            player: B,
            total: 20.into(),
        },
    ];
    input.mana = vec![FloatingMana {
        player: A,
        mana_type: ManaType::Blue,
        amount: huge.clone(),
    }];
    let source = GameState::initialize_scheduled(
        GameId(90),
        context(&input.creature_vocabulary),
        input,
        TurnStart {
            number: u64::MAX,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let mut view = scope(&source, viewer_a());
    let snapshot = view.project(&metadata(), &Display::default()).unwrap();
    assert_eq!(snapshot.players[0].life, huge);
    assert_eq!(
        snapshot.players[0]
            .mana_pool
            .iter()
            .find(|entry| entry.color == ManaColor::Blue)
            .unwrap()
            .amount
            .as_rules_integer(),
        &huge
    );
    assert_eq!(
        snapshot.turn.as_ref().unwrap().number,
        RulesCount::try_from(u64::MAX.to_string()).unwrap()
    );
    assert_eq!(
        snapshot.turn.as_ref().unwrap().active_seat_ids,
        vec![viewer_a()]
    );
    assert_eq!(
        snapshot.turn.as_ref().unwrap().priority_seat_ids,
        vec![viewer_a()]
    );

    assert_eq!(
        snapshot.visible_objects[0]
            .public_properties
            .as_ref()
            .unwrap()
            .power,
        Some((-3).into())
    );
    capture(&snapshot);
    let live = action_state();
    let mut live_view = scope(&live, viewer_a());
    let prior = live_view
        .issue(NativeReference::Object(object(&live, 3)))
        .unwrap();
    let before = live_view.references.clone();
    assert!(matches!(
        live_view.project(
            &metadata(),
            &Display {
                fail_labels: true,
                ..Display::default()
            }
        ),
        Err(NativeProjectionError::MissingDisplay)
    ));
    assert!(live_view.references == before);
    assert!(
        live_view
            .issue(NativeReference::Object(object(&live, 3)))
            .unwrap()
            == prior
    );
    assert!(matches!(
        live_view.project(
            &metadata(),
            &Display {
                invalid_text: true,
                ..Display::default()
            }
        ),
        Err(NativeProjectionError::InvalidSnapshot)
    ));
    assert!(live_view.references == before);

    let mut input = seed(vec![
        card(
            1,
            A,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ),
        card(
            2,
            B,
            ObjectDestination::Hand,
            Program::artifact(None, vec![]),
        ),
        card(
            3,
            A,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ),
    ]);
    input.life = vec![
        StartingLife {
            player: A,
            total: 0.into(),
        },
        StartingLife {
            player: B,
            total: 20.into(),
        },
    ];
    let terminal = GameState::initialize(GameId(90), context(&input.creature_vocabulary), input)
        .unwrap()
        .into_state();
    assert!(terminal.outcome().is_some());
    let mut view = scope(&terminal, viewer_b());
    let mut full = metadata();
    full.disclosure = NativeDisclosure::CompletedParticipant;
    let snapshot = view.project(&full, &Display::default()).unwrap();
    assert_eq!(snapshot.visible_objects.len(), 3);
    let library = snapshot
        .zones
        .iter()
        .find(|zone| {
            zone.zone_type() == PlayerZoneKind::Library && zone.owner_seat_id() == Some(viewer_a())
        })
        .unwrap();
    assert!(library.order_known());
    let ordered = terminal
        .execution()
        .window()
        .cards()
        .library(A)
        .iter()
        .map(|id| view.issue(NativeReference::Object(*id)).unwrap())
        .collect::<Vec<_>>();
    assert!(library.objects() == ordered);

    assert!(
        snapshot
            .zones
            .iter()
            .all(|zone| matches!(zone, PlayerZone::Visible { .. }))
    );
    assert!(snapshot.players[0].eliminated);
    capture(&snapshot);
}
fn normalize_view(snapshot: &PlayerSnapshot, scope: &NativeScope<'_>) -> serde_json::Value {
    use spellwake_engine::object_identity::ObjectZone;
    use std::collections::BTreeMap;
    let mut names = BTreeMap::new();
    for (handle, reference) in &scope.references {
        let role = match reference {
            NativeReference::Object(id) => format!(
                "visible-card-{}",
                scope
                    .source
                    .execution()
                    .window()
                    .cards()
                    .get(*id)
                    .unwrap()
                    .card_id()
                    .unwrap()
                    .0
            ),
            NativeReference::Zone(zone) => match zone {
                ObjectZone::Library(seat) => format!("library-{}", seat.0),
                ObjectZone::Hand(seat) => format!("hand-{}", seat.0),
                ObjectZone::Graveyard(seat) => format!("graveyard-{}", seat.0),
                ObjectZone::Battlefield => "battlefield".into(),
                ObjectZone::Stack => "stack".into(),
                ObjectZone::Exile => "exile".into(),
                ObjectZone::Command => "command".into(),
                ObjectZone::OutsideTheGame(seat) => format!("outside-the-game-{}", seat.0),
                ObjectZone::Ante => "ante".into(),
                ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => {
                    "absolutely-removed-from-the-freaking-game-forever".into()
                }
            },
            NativeReference::ManaAbility { source, ability } => format!(
                "visible-mana-{}-{ability:?}",
                scope
                    .source
                    .execution()
                    .window()
                    .cards()
                    .get(*source)
                    .unwrap()
                    .card_id()
                    .unwrap()
                    .0
            ),
            _ => panic!("unexpected noninterference fixture reference"),
        };
        names.insert(handle.as_str().to_owned(), role);
    }
    fn rewrite(value: &mut serde_json::Value, names: &BTreeMap<String, String>) {
        match value {
            serde_json::Value::String(text) => {
                if let Some(replacement) = names.get(text) {
                    *text = replacement.clone();
                }
            }
            serde_json::Value::Array(values) => {
                for value in values {
                    rewrite(value, names);
                }
            }
            serde_json::Value::Object(values) => {
                for value in values.values_mut() {
                    rewrite(value, names);
                }
            }
            _ => {}
        }
    }
    let mut value = serde_json::to_value(snapshot).unwrap();
    rewrite(&mut value, &names);
    value["visibleObjects"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|object| object["handle"].as_str().unwrap().to_owned());
    for zone in value["zones"].as_array_mut().unwrap() {
        if zone.get("orderKnown") == Some(&serde_json::Value::Bool(false)) {
            zone["objects"]
                .as_array_mut()
                .unwrap()
                .sort_by_key(|entry| entry.as_str().unwrap().to_owned());
        }
    }
    value
}
#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; actual snapshot mechanisms, not card qualification"]
fn hidden_identity_and_library_order_do_not_change_permitted_projection() {
    fn world(reverse: bool) -> GameState {
        let mut libraries = vec![
            card(
                3,
                A,
                ObjectDestination::LibraryBottom,
                Program::artifact(None, vec![]),
            ),
            card(
                4,
                A,
                ObjectDestination::LibraryBottom,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
        ];
        if reverse {
            libraries.reverse();
        }
        let mut cards = vec![
            card(
                1,
                A,
                ObjectDestination::Hand,
                Program::artifact(None, vec![]),
            ),
            card(
                2,
                B,
                ObjectDestination::Hand,
                if reverse {
                    Program::land(BTreeSet::from([LandType::Island]), vec![])
                } else {
                    Program::artifact(None, vec![])
                },
            ),
            card(
                5,
                A,
                ObjectDestination::Battlefield { controller: A },
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
        ];
        cards.extend(libraries);
        state(cards)
    }
    let left = world(false);
    let right = world(true);
    let private_order = |source: &GameState| {
        source
            .execution()
            .window()
            .cards()
            .library(A)
            .iter()
            .map(|id| {
                source
                    .execution()
                    .window()
                    .cards()
                    .get(*id)
                    .unwrap()
                    .card_id()
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_ne!(private_order(&left), private_order(&right));
    assert_ne!(
        left.execution().base_program(object(&left, 2)),
        right.execution().base_program(object(&right, 2))
    );
    let mut a = scope(&left, viewer_a());
    let mut b = scope(&right, viewer_a());
    let da = Display::default();
    let db = Display::default();
    let va = a.project(&metadata(), &da).unwrap();
    let vb = b.project(&metadata(), &db).unwrap();
    assert_eq!(normalize_view(&va, &a), normalize_view(&vb, &b));
    assert_eq!(*da.seen.borrow(), *db.seen.borrow());
    capture(&va);
    capture(&vb);
}
#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; actual snapshot mechanisms, not card qualification"]
fn stack_targets_leave_anonymous_occurrence_counts_without_incarnation_rebinding() {
    let initial = state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_CREATURE,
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
                BodyTarget::SINGLE_CREATURE,
                vec![Instruction::ZoneOp(Box::new(
                    spellwake_engine::toolbox::ZoneOpSpec::move_all(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        spellwake_engine::toolbox::ZoneDest::Hand,
                    ),
                ))],
            ),
        ),
        card(
            3,
            B,
            ObjectDestination::Battlefield { controller: B },
            Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        ),
    ]);
    let old = object(&initial, 3);
    let mut current = initial;
    for id in [1, 2] {
        current = bridged(&current, viewer_a(), |view| PlayerAction::CastTargeted {
            source: view
                .issue(NativeReference::Object(object(&current, id)))
                .unwrap(),
            target: PlayerTarget::Object {
                handle: view
                    .issue(NativeReference::Object(object(&current, 3)))
                    .unwrap(),
            },
            payment: None,
        });
    }
    current = bridged(&current, viewer_a(), |_| PlayerAction::Pass {});
    current = bridged(&current, viewer_b(), |_| PlayerAction::Pass {});
    assert_ne!(old, object(&current, 3));
    for viewer in [viewer_a(), viewer_b()] {
        let mut view = scope(&current, viewer);
        let snapshot = view.project(&metadata(), &Display::default()).unwrap();
        assert_eq!(snapshot.stack.len(), 1);
        assert!(snapshot.stack[0].targets.is_empty());
        assert_eq!(
            snapshot.stack[0].unavailable_targets,
            RulesCount::try_from("1".to_owned()).unwrap()
        );
        capture(&snapshot);
    }
    let initial = state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(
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
        ),
        card(
            2,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::single_spell(spellwake_engine::program::SpellFilter::any()),
                vec![Instruction::StackOp(Box::new(
                    spellwake_engine::toolbox::StackOpSpec::counter_targeted(
                        spellwake_engine::toolbox::CounterDestination::Graveyard,
                    ),
                ))],
            ),
        ),
        card(
            3,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::single_spell(spellwake_engine::program::SpellFilter::any()),
                vec![Instruction::StackOp(Box::new(
                    spellwake_engine::toolbox::StackOpSpec::counter_targeted(
                        spellwake_engine::toolbox::CounterDestination::Graveyard,
                    ),
                ))],
            ),
        ),
    ]);
    let mut current = bridged(&initial, viewer_a(), |view| PlayerAction::CastUntargeted {
        source: view
            .issue(NativeReference::Object(object(&initial, 1)))
            .unwrap(),
        payment: None,
    });
    let original = current.execution().window().entries()[0].id();
    for id in [2, 3] {
        current = bridged(&current, viewer_a(), |view| PlayerAction::CastTargeted {
            source: view
                .issue(NativeReference::Object(object(&current, id)))
                .unwrap(),
            target: PlayerTarget::Stack {
                handle: view.issue(NativeReference::Stack(original)).unwrap(),
            },
            payment: None,
        });
    }
    current = bridged(&current, viewer_a(), |_| PlayerAction::Pass {});
    current = bridged(&current, viewer_b(), |_| PlayerAction::Pass {});
    let mut view = scope(&current, viewer_a());
    let snapshot = view.project(&metadata(), &Display::default()).unwrap();
    assert_eq!(snapshot.stack.len(), 1);
    assert!(snapshot.stack[0].targets.is_empty());
    assert_eq!(
        snapshot.stack[0].unavailable_targets,
        RulesCount::try_from("1".to_owned()).unwrap()
    );
    capture(&snapshot);
}

#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; public item boundary only, not capacity qualification"]
fn projected_item_limit_rejects_atomically_and_accepts_the_exact_bound() {
    for (size, valid) in [(MAX_PLAYER_ITEMS, true), (MAX_PLAYER_ITEMS + 1, false)] {
        let cards = (0..size)
            .map(|index| {
                card(
                    u64::try_from(index).unwrap() + 1,
                    A,
                    ObjectDestination::Battlefield { controller: A },
                    Program::artifact(None, vec![]),
                )
            })
            .collect();
        let source = state(cards);
        let before = source.clone();
        let mut view = scope(&source, viewer_a());
        let registry = view.references.clone();
        let result = view.project(&metadata(), &Display::default());
        if valid {
            let snapshot = result.unwrap();
            assert_eq!(snapshot.visible_objects.len(), MAX_PLAYER_ITEMS);
            capture(&snapshot);
        } else {
            assert!(matches!(
                result,
                Err(NativeProjectionError::InvalidSnapshot)
            ));
            assert!(view.references == registry);
        }
        assert_eq!(source, before);
    }
}

fn assert_display_trace(snapshot: &PlayerSnapshot, view: &NativeScope<'_>, display: &Display) {
    use spellwake_engine::{effects::DamageDecision, game::RuleFrame};
    let source = view.source;
    let evaluated = source.execution().evaluated_characteristics().unwrap();
    let mut expected = vec![];
    for object in &snapshot.visible_objects {
        let NativeReference::Object(id) = view.reference(&object.handle).unwrap() else {
            panic!("object binding")
        };
        let physical = source.execution().window().cards().get(id).unwrap();
        let current = evaluated.get(id).unwrap();
        if matches!(object.identity, PlayerObjectIdentity::Known { .. }) {
            // The controller can inspect the underlying card while its
            // copiable characteristics remain those of a face-down creature.
            let program = if physical.face_down().is_some() {
                source.execution().base_program(id)
            } else {
                source.execution().copiable_program(id)
            };
            expected.push(DisplayCall::Object(
                physical.clone(),
                program.unwrap().clone(),
            ));
        }
        for ability in &object.abilities {
            let reference = match view.reference(&ability.handle).unwrap() {
                NativeReference::ManaAbility { source, ability } => {
                    assert_eq!(source, id);
                    NativeAbilityReference::Mana(ability)
                }
                NativeReference::ActivatedAbility { source, ability } => {
                    assert_eq!(source, id);
                    NativeAbilityReference::Activated(ability)
                }
                NativeReference::TriggeredAbility { source, ability } => {
                    assert_eq!(source, id);
                    NativeAbilityReference::Triggered(ability)
                }
                NativeReference::ContinuousAbility { source, ability } => {
                    assert_eq!(source, id);
                    NativeAbilityReference::Continuous(ability)
                }
                _ => panic!("ability binding"),
            };
            if physical.face_down().is_none() {
                expected.push(DisplayCall::Ability(
                    physical.clone(),
                    current.clone(),
                    reference,
                ));
            }
        }
    }
    let public_reveals = source
        .search_reveals()
        .into_iter()
        .chain(source.cascade_reveals())
        .chain(source.face_down_reveals());
    for (object, definition) in public_reveals {
        if view
            .binding
            .seats
            .iter()
            .any(|seat| seat.native_seat == object.owner())
        {
            expected.push(DisplayCall::Object(object.clone(), definition.clone()));
        }
    }
    for entry in source.execution().window().entries() {
        if let spellwake_engine::stack_window::StackKind::SpellCopy { copied_from, .. } =
            entry.kind()
        {
            // A copy has no physical card for the display callback. Its public
            // provenance is the original entry, for as long as that entry exists.
            let find = |id| {
                snapshot.stack.iter().find(|item|
                matches!(view.reference(&item.handle), Ok(NativeReference::Stack(key)) if key == id))
            };
            let copy = find(entry.id()).expect("visible spell copy");
            assert!(copy.copy_of.as_ref() == find(*copied_from).map(|item| &item.handle));
            assert!(copy.label == "Spell copy" || copy.label.ends_with(" (copy)"));
            continue;
        }
        if matches!(
            entry.kind(),
            spellwake_engine::stack_window::StackKind::Speed
                | spellwake_engine::stack_window::StackKind::Monarch
                | spellwake_engine::stack_window::StackKind::DelayedCopy { .. }
                | spellwake_engine::stack_window::StackKind::Emblem { .. }
        ) {
            continue;
        }
        expected.push(DisplayCall::Stack(
            entry.clone(),
            source.execution().stack_body(entry.id()).cloned(),
            source.execution().execution_bindings(entry.id()).cloned(),
        ));
    }
    if let Some(pending) = source
        .pending_decision()
        .filter(|pending| pending.chooser() == view.binding.actor)
    {
        match pending.frame() {
            RuleFrame::TimestampOrder(frame) => {
                for preview in frame.members() {
                    expected.push(DisplayCall::Token(preview.clone()));
                }
            }
            RuleFrame::Triggers(frame) => {
                for id in frame.instances() {
                    if source.execution().waiting_speed_trigger(*id).is_some() {
                        continue;
                    }
                    let instance = source
                        .execution()
                        .waiting_triggers()
                        .find(|value| value.id == *id)
                        .unwrap();
                    let label = snapshot
                        .decisions
                        .iter()
                        .find_map(|decision| {
                            let PlayerDomain::Ordering { labels, .. } = &decision.domain else {
                                return None;
                            };
                            labels.iter().find(|label| {
                                matches!(view.reference(&label.handle),
                            Ok(NativeReference::Trigger(key)) if key == *id)
                            })
                        })
                        .expect("each actual waiting trigger has a label");
                    let visible = snapshot.visible_objects.iter().find(|object| matches!(
                        view.reference(&object.handle), Ok(NativeReference::Object(key)) if key == instance.source.object.id()));
                    if instance.source.object.face_down().is_some() {
                        assert!(label.source_object.is_none() && label.oracle_text.is_none());
                    } else if let Some(object) = visible {
                        assert!(label.source_object.as_ref() == Some(&object.handle));
                    } else {
                        assert!(label.source_object.is_none());
                        expected.push(DisplayCall::Trigger(instance.clone()));
                    }
                }
            }
            RuleFrame::EntryChoice(frame) => {
                let obj = source
                    .execution()
                    .window()
                    .cards()
                    .get(frame.object())
                    .unwrap();
                let prog = source.execution().copiable_program(frame.object()).unwrap();
                expected.push(DisplayCall::Object(obj.clone(), prog.clone()));
            }
            RuleFrame::Damage(DamageDecision::Allocation(frame)) => {
                for attempt in frame.eligible() {
                    expected.push(DisplayCall::Prevention(attempt.clone()));
                }
            }
            RuleFrame::RevealedPiles(frame) => {
                use spellwake_engine::effects::PileChoice;
                let ids: &[_] = match frame.choice() {
                    PileChoice::Divide(ids)
                    | PileChoice::BottomOrder(ids)
                    | PileChoice::GraveyardOrder(ids) => ids,
                    // Already projected once as visible library objects.
                    PileChoice::Take { .. } => &[],
                };
                for &id in ids {
                    let obj = source.execution().window().cards().get(id).unwrap();
                    let prog = source.execution().copiable_program(id).unwrap();
                    expected.push(DisplayCall::Object(obj.clone(), prog.clone()));
                }
            }
            RuleFrame::DamageSourceChoice(frame) => {
                for &damage_source in frame.sources() {
                    if let spellwake_engine::damage::DamageSourceId::Object(id) = damage_source {
                        if let Some(obj) = source.execution().window().cards().get(id) {
                            if obj.face_down().is_none()
                                && let Some(prog) =
                                    source.execution().copiable_program(id).or_else(|| {
                                        obj.card_id().and_then(|cid| {
                                            source
                                                .execution()
                                                .programs()
                                                .find(|(key, _)| *key == cid)
                                                .map(|(_, p)| p)
                                        })
                                    })
                            {
                                expected.push(DisplayCall::Object(obj.clone(), prog.clone()));
                            }
                        } else if let Some(departed) =
                            source.execution().departed_damage_sources().get(&id)
                            && departed.object.face_down().is_none()
                            && let Some(prog) =
                                source.execution().copiable_program(id).or_else(|| {
                                    departed.object.card_id().and_then(|cid| {
                                        source
                                            .execution()
                                            .programs()
                                            .find(|(key, _)| *key == cid)
                                            .map(|(_, p)| p)
                                    })
                                })
                        {
                            expected
                                .push(DisplayCall::Object(departed.object.clone(), prog.clone()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let calls = display.calls.borrow();
    assert_eq!(calls.len(), expected.len());
    for call in expected {
        assert!(
            calls.contains(&call),
            "description callback changed native provenance"
        );
    }
}

#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; actual current properties and copied-description inputs only"]
fn projected_current_control_counters_damage_tap_and_copy_use_actual_native_owners() {
    use spellwake_contracts::names::{EnglishCardName, ObjectNames};
    use spellwake_engine::characteristics::{
        AbilityChange, Color, ControlRecipient, KeywordAbility, PermanentSelector,
        ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec, StaticAbilityId,
        StaticContinuousAbility, StaticPart, StaticParts,
    };
    use spellwake_engine::program::{
        CardType, Supertype, TriggerGrouping, TriggeredAbility, TriggeredAbilityId,
    };
    let elf = vocabulary().resolve_label("Elf").unwrap();
    let mut target = Program::creature(None, 1.into(), 5.into(), BTreeSet::from([elf]));
    target.printed_keywords.insert(KeywordAbility::Flying);
    target.names = ObjectNames::new(vec![
        EnglishCardName::new("Named resource creature".into()).unwrap(),
        EnglishCardName::new("\u{e000}".into()).unwrap(),
        EnglishCardName::new("\u{10000}".into()).unwrap(),
    ])
    .unwrap();
    target.card_types.insert(CardType::Land);
    target.land_subtypes.insert(LandType::Forest);
    target.supertypes = BTreeSet::from([Supertype::Basic, Supertype::Legendary]);
    target.color_indicator = Some(BTreeSet::from([Color::Blue]));
    target.continuous = Some(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(9),
        selector: PermanentSelector::default(),
        parts: StaticParts(vec![StaticPart::Abilities(AbilityChange::grant_keywords(
            [KeywordAbility::Haste, KeywordAbility::Vigilance],
        ))]),
    });
    target.triggered = vec![TriggeredAbility {
        id: TriggeredAbilityId(8),
        condition: spellwake_engine::program::TriggerSpec::becomes_tapped(
            spellwake_engine::program::ObjectFilter::self_object(),
        ),
        grouping: TriggerGrouping::EachOccurrence,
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
    }];
    let copy = ActivatedAbility {
        id: ActivatedAbilityId(7),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_PERMANENT,
            vec![Instruction::ApplyContinuous(Box::new(
                spellwake_engine::toolbox::ApplyContinuousSpec::become_copy(
                    spellwake_engine::toolbox::ObjectQuery::EffectSubject(Box::new(
                        spellwake_engine::program::EffectSubject::AbilitySource,
                    )),
                    spellwake_engine::toolbox::ObjectQuery::from_move_subject(
                        spellwake_engine::program::MoveSubjectRef::TargetObject,
                    ),
                    ResolvedDuration::NoStatedDuration,
                    spellwake_engine::program::CopyExceptions::default(),
                ),
            ))],
        ),
    };
    let source = main_state(vec![
        card(
            1,
            B,
            ObjectDestination::Battlefield { controller: B },
            target,
        ),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            Program::artifact(None, vec![copy]),
        ),
        card(
            10,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_PERMANENT,
                vec![Instruction::ApplyContinuous(Box::new(
                    spellwake_engine::toolbox::ApplyContinuousSpec::resolved_parts(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        ResolvedPartsSpec(vec![ResolvedPartSpec::Control(
                            ControlRecipient::ResolvingController,
                        )]),
                        ResolvedDuration::NoStatedDuration,
                    ),
                ))],
            ),
        ),
        card(
            20,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_CREATURE,
                vec![Instruction::MutateObject(Box::new(
                    spellwake_engine::toolbox::MutateObjectSpec::all(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        spellwake_engine::toolbox::ObjectMutation::Counters(
                            spellwake_engine::toolbox::CounterOp::Add {
                                kind: spellwake_engine::effects::CounterKind::PlusOne,
                                amount: spellwake_engine::program::ValueExpr::literal(2),
                            },
                        ),
                    ),
                ))],
            ),
        ),
        card(
            21,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_CREATURE,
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
    ]);
    let mut current = bridged(&source, viewer_a(), |view| PlayerAction::CastTargeted {
        source: view
            .issue(NativeReference::Object(object(&source, 10)))
            .unwrap(),
        target: PlayerTarget::Object {
            handle: view
                .issue(NativeReference::Object(object(&source, 1)))
                .unwrap(),
        },
        payment: None,
    });
    current = bridged(&current, viewer_a(), |_| PlayerAction::Pass {});
    current = bridged(&current, viewer_b(), |_| PlayerAction::Pass {});
    current = bridged(&current, viewer_a(), |view| PlayerAction::ActivateMana {
        source: view
            .issue(NativeReference::Object(object(&current, 1)))
            .unwrap(),
        ability: view
            .issue(NativeReference::ManaAbility {
                source: object(&current, 1),
                ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
            })
            .unwrap(),
    });
    for id in [20, 21] {
        current = bridged(&current, viewer_a(), |view| PlayerAction::CastTargeted {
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
        current = bridged(&current, viewer_a(), |_| PlayerAction::Pass {});
        current = bridged(&current, viewer_b(), |_| PlayerAction::Pass {});
    }
    let mut view = scope(&current, viewer_a());
    let display = Display::default();
    let snapshot = view.project(&metadata(), &display).unwrap();
    assert_display_trace(&snapshot, &view, &display);
    let native = object(&current, 1);
    let handle = view.issue(NativeReference::Object(native)).unwrap();
    let projected = snapshot
        .visible_objects
        .iter()
        .find(|value| value.handle == handle)
        .unwrap();
    let properties = projected.public_properties.as_ref().unwrap();
    assert_eq!(projected.owner_seat_id, viewer_b());
    assert_eq!(projected.controller_seat_id, Some(viewer_a()));
    assert!(projected.tapped);
    assert_eq!(
        projected.damage_marked,
        RulesCount::try_from("1".to_owned()).unwrap()
    );
    assert_eq!(projected.counters.len(), 1);
    assert_eq!(projected.counters[0].name, "+1/+1");
    assert_eq!(
        projected.counters[0].count,
        RulesCount::try_from("2".to_owned()).unwrap()
    );
    assert_eq!(properties.power, Some(3.into()));
    assert_eq!(properties.toughness, Some(7.into()));
    assert!(properties.card_types == vec![PlayerCardType::Land, PlayerCardType::Creature]);
    assert!(properties.supertypes == vec![PlayerSupertype::Basic, PlayerSupertype::Legendary]);
    assert!(properties.colors == vec![ManaColor::Blue]);
    assert!(properties.land_types == vec![PlayerLandType::Forest]);
    assert_eq!(properties.creature_types[0].as_str(), "Elf");
    assert!(
        properties.keywords
            == vec![
                PlayerKeyword::Haste,
                PlayerKeyword::Vigilance,
                PlayerKeyword::Flying
            ]
    );
    assert!(
        projected
            .abilities
            .iter()
            .any(|ability| ability.kind == PlayerAbilityKind::Mana)
    );
    assert!(
        projected
            .abilities
            .iter()
            .any(|ability| ability.kind == PlayerAbilityKind::Triggered)
    );
    assert!(
        projected
            .abilities
            .iter()
            .any(|ability| ability.kind == PlayerAbilityKind::Continuous)
    );
    let PlayerObjectIdentity::Known { current_names, .. } = &projected.identity else {
        panic!("known identity")
    };
    assert_eq!(
        current_names.iter().next().unwrap().as_str(),
        "Named resource creature"
    );
    assert_eq!(
        current_names
            .iter()
            .map(|name| name.as_str())
            .collect::<Vec<_>>(),
        vec!["Named resource creature", "\u{e000}", "\u{10000}"]
    );

    capture(&snapshot);
    // Put the copy ability above the pending public tap trigger, then resolve it.
    current = bridged(&current, viewer_a(), |view| PlayerAction::ActivateAbility {
        source: view
            .issue(NativeReference::Object(object(&current, 2)))
            .unwrap(),
        ability: view
            .issue(NativeReference::ActivatedAbility {
                source: object(&current, 2),
                ability: spellwake_engine::characteristics::ActivatedAbilityKey::Printed(
                    ActivatedAbilityId(7),
                ),
            })
            .unwrap(),
        target: PlayerTarget::Object {
            handle: view
                .issue(NativeReference::Object(object(&current, 1)))
                .unwrap(),
        },
        payment: None,
    });
    current = bridged(&current, viewer_a(), |_| PlayerAction::Pass {});
    current = bridged(&current, viewer_b(), |_| PlayerAction::Pass {});
    let mut view = scope(&current, viewer_a());
    let display = Display::default();
    let snapshot = view.project(&metadata(), &display).unwrap();
    assert_display_trace(&snapshot, &view, &display);
    let handle = view
        .issue(NativeReference::Object(object(&current, 2)))
        .unwrap();
    let copied = snapshot
        .visible_objects
        .iter()
        .find(|value| value.handle == handle)
        .unwrap();
    let properties = copied.public_properties.as_ref().unwrap();
    assert_eq!(copied.owner_seat_id, viewer_a());
    assert_eq!(copied.controller_seat_id, Some(viewer_a()));
    assert!(!copied.tapped);
    assert!(copied.counters.is_empty());
    assert_eq!(
        copied.damage_marked,
        RulesCount::try_from("0".to_owned()).unwrap()
    );
    assert_eq!(properties.power, Some(1.into()));
    assert_eq!(properties.toughness, Some(5.into()));
    assert!(
        current.execution().copiable_program(object(&current, 2))
            != current.execution().base_program(object(&current, 2))
    );
    assert!(
        copied
            .abilities
            .iter()
            .all(|ability| ability.kind != PlayerAbilityKind::Activated)
    );
    capture(&snapshot);
}
#[test]
#[ignore = "requires explicitly supplied genuine vocabulary; typed public-source guard, not an invented damage frame"]
fn captured_damage_sources_keep_public_provenance_after_departure() {
    use crate::native_game::projection::ensure_public_damage_source;
    use spellwake_engine::damage::DamageSource;
    let source = state(vec![
        card(
            1,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_CREATURE,
                vec![Instruction::ZoneOp(Box::new(
                    spellwake_engine::toolbox::ZoneOpSpec::move_all(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        spellwake_engine::toolbox::ZoneDest::Hand,
                    ),
                ))],
            ),
        ),
        card(
            2,
            B,
            ObjectDestination::Battlefield { controller: B },
            Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        ),
        card(
            3,
            B,
            ObjectDestination::Hand,
            Program::artifact(None, vec![]),
        ),
        card(
            4,
            A,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ),
    ]);
    let captured = source
        .execution()
        .window()
        .cards()
        .get(object(&source, 2))
        .unwrap()
        .clone();
    let public = DamageSource::Object {
        object: captured.clone(),
        controller: B,
    };
    assert!(ensure_public_damage_source(&public, A).is_ok());
    for id in [3, 4] {
        let private = DamageSource::Object {
            object: source
                .execution()
                .window()
                .cards()
                .get(object(&source, id))
                .unwrap()
                .clone(),
            controller: B,
        };
        assert!(matches!(
            ensure_public_damage_source(&private, A),
            Err(NativeProjectionError::HiddenReference)
        ));
    }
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
    let passed = bridged(&cast, viewer_a(), |_| PlayerAction::Pass {});
    let departed = bridged(&passed, viewer_b(), |_| PlayerAction::Pass {});
    assert!(
        departed
            .execution()
            .window()
            .cards()
            .get(captured.id())
            .is_none()
    );
    assert_ne!(object(&departed, 2), captured.id());
    assert!(ensure_public_damage_source(&public, A).is_ok());
    // A native StackEntryId is obtained from an actual copy, never from a scalar.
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
                            spellwake_engine::program::ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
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
    let cast = bridged(&source, viewer_a(), |view| PlayerAction::CastUntargeted {
        source: view
            .issue(NativeReference::Object(object(&source, 1)))
            .unwrap(),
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
    let passed = bridged(&copied, viewer_a(), |_| PlayerAction::Pass {});
    let pending = bridged(&passed, viewer_b(), |_| PlayerAction::Pass {});
    assert!(
        pending.pending_decision().is_none(),
        "targetless copy retains without a chooser"
    );
    let retained = pending;
    let copy = *retained
        .execution()
        .window()
        .spell_copies()
        .keys()
        .next()
        .unwrap();
    let provenance = DamageSource::SpellCopy {
        entry: copy,
        controller: A,
    };
    assert!(ensure_public_damage_source(&provenance, B).is_ok());
    // This tests the typed provenance gate, not a fabricated Allocation frame:
    // current singleton copied-spell damage cannot issue a multi-attempt domain.
}

#[test]
#[ignore = "requires source-qualified creature vocabulary"]
fn typecycling_private_search_and_public_reveal_replay_through_player_inputs() {
    use spellwake_engine::program::LibrarySearch;
    let mut cycler = Program::artifact(Some(ManaCost::free()), vec![]);
    cycler.activated.push(ActivatedAbility::typecycling(
        ActivatedAbilityId(6),
        ManaCost::free(),
        LibrarySearch::land_subtype_to_hand(LandType::Island),
    ));
    let mut castable = Program::artifact(Some(ManaCost::free()), vec![]);
    castable.cast_while_searching_library = true;
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, cycler),
        card(
            2,
            A,
            ObjectDestination::LibraryBottom,
            Program::land(BTreeSet::from([LandType::Island]), vec![]),
        ),
        card(3, A, ObjectDestination::LibraryBottom, castable),
        card(
            4,
            B,
            ObjectDestination::LibraryBottom,
            Program::land(BTreeSet::from([LandType::Island]), vec![]),
        ),
    ]);
    let mut caller = scope(&source, viewer_a());
    let snapshot = caller.project(&metadata(), &Display::default()).unwrap();
    let hand = &snapshot.visible_objects[0];
    let ability = hand
        .abilities
        .iter()
        .find(|a| a.kind == PlayerAbilityKind::Cycling)
        .expect("hand ability visible");
    let original = command(
        &caller,
        PlayerAction::Cycle {
            source: hand.handle.clone(),
            ability: ability.handle.clone(),
            chosen_x: None,
            payment: None,
        },
    );
    let paid = caller.propose(&original).unwrap();
    super::input_codec::verify(&caller, &paid);
    let first = bridged(paid.candidate().state(), viewer_a(), |_| {
        PlayerAction::Pass {}
    });
    let pending = bridged(&first, viewer_b(), |_| PlayerAction::Pass {});
    let mut chooser = scope(&pending, viewer_a());
    let display = Display::default();
    let searching = chooser.project(&metadata(), &display).unwrap();
    let [decision] = searching.decisions.as_slice() else {
        panic!("expected one private search");
    };
    let PlayerDomain::LibrarySearch {
        cast_offers,
        inspected,
        eligible,
        ..
    } = &decision.domain
    else {
        panic!("expected search contents")
    };
    assert_eq!(inspected.len(), 2);
    assert_eq!(eligible.len(), 1);
    assert!(display.seen.borrow().contains(&Some(CardId(2))));
    assert!(display.seen.borrow().contains(&Some(CardId(3))));
    assert!(!display.seen.borrow().contains(&Some(CardId(4))));
    let mut observer = scope(&pending, viewer_b());
    let display = Display::default();
    assert!(
        observer
            .project(&metadata(), &display)
            .unwrap()
            .decisions
            .is_empty()
    );
    assert!(!display.seen.borrow().contains(&Some(CardId(2))));
    assert!(!display.seen.borrow().contains(&Some(CardId(3))));
    let [cast] = cast_offers.as_slice() else {
        panic!("expected private cast during search")
    };
    assert!(cast.source != eligible[0].handle);
    let cast_command = command(
        &chooser,
        PlayerAction::CastUntargeted {
            source: cast.source.clone(),
            payment: Some(cast.payment.clone().expect("free search cast")),
        },
    );
    let played = chooser.propose(&cast_command).unwrap();
    super::input_codec::verify(&chooser, &played);
    let resumed = scope(played.candidate().state(), viewer_a())
        .project(&metadata(), &Display::default())
        .unwrap();
    assert!(
        matches!(&resumed.decisions[0].domain, PlayerDomain::LibrarySearch {
        inspected, eligible, cast_offers, ..
    } if inspected.len() == 1 && eligible.len() == 1 && cast_offers.is_empty())
    );
    assert!(
        chooser
            .propose(&command(
                &chooser,
                PlayerAction::CastUntargeted {
                    source: eligible[0].handle.clone(),
                    payment: None
                }
            ))
            .is_err()
    );
    let choice = command(
        &chooser,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Objects {
                objects: vec![eligible[0].handle.clone()],
            },
        },
    );
    decision
        .validate_response(&choice, viewer_a(), &[viewer_a(), viewer_b()], &[])
        .unwrap();
    let found = chooser.propose(&choice).unwrap();
    super::input_codec::verify(&chooser, &found);
    for viewer in [viewer_a(), viewer_b()] {
        let display = Display::default();
        let seen = scope(found.candidate().state(), viewer)
            .project(&metadata(), &display)
            .unwrap();
        let seat = seen
            .players
            .iter()
            .find(|p| p.seat_id == viewer_a())
            .unwrap();
        assert!(seat.search_reveal.is_some());
        assert!(display.seen.borrow().contains(&Some(CardId(2))));
        assert!(!display.seen.borrow().contains(&Some(CardId(3))));
        assert!(!display.seen.borrow().contains(&Some(CardId(4))));
        if viewer == viewer_b() {
            assert_eq!(seen.visible_objects.len(), 1); // Only the discarded cycler is public.
        }
    }
}

#[test]
#[ignore = "requires source-qualified creature vocabulary"]
fn cast_escape_from_graveyard_replays_the_alternative_and_exact_object_payment() {
    use spellwake_engine::program::ConditionalCastCost;
    let mut spell = instant(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(
            spellwake_engine::toolbox::AdjustLifeSpec::gain(
                spellwake_engine::toolbox::PlayerSelector::Resolving(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                ),
                spellwake_engine::program::ValueExpr::literal(2),
            ),
        ))],
    );
    spell.conditional_cost = Some(ConditionalCastCost::Escape {
        mana: ManaCost::free(),
        exile: 2,
        entry_counters: 0,
        extra_costs: Vec::new(),
        min_card_types: 0,
    });
    let resource = Program::artifact(None, vec![]);
    let state = main_state(vec![
        card(1, A, ObjectDestination::Graveyard, spell),
        card(2, A, ObjectDestination::Graveyard, resource.clone()),
        card(3, A, ObjectDestination::Graveyard, resource),
    ]);
    let mut view = scope(&state, viewer_a());
    let source = view
        .issue(NativeReference::Object(object(&state, 1)))
        .unwrap();
    let resources = [2, 3]
        .into_iter()
        .map(|n| PlayerCastResource::Escape {
            source: view
                .issue(NativeReference::Object(object(&state, n)))
                .unwrap(),
        })
        .collect();
    let request = command(
        &view,
        PlayerAction::CastWithResources {
            face: None,
            adventure: false,
            hybrid_choices: Vec::new(),
            fixed_targets: vec![],
            chosen_x: None,
            permanent_targets: vec![],
            slot_targets: vec![],
            target_division: vec![],
            modes: vec![],
            source,
            target: None,
            payment: None,
            use_alternative: true,
            resources,
            additional: vec![],
            intent: None,
            gift_recipient_seat_id: None,
            sticker_kicker: false,
        },
    );
    let proposed = view.propose(&request).unwrap();
    super::input_codec::verify(&view, &proposed);
    let cast = proposed.candidate().state();
    for n in [2, 3] {
        assert_eq!(
            cast.execution()
                .window()
                .cards()
                .get(object(cast, n))
                .unwrap()
                .zone(),
            ObjectZone::Exile
        );
    }
    let step = bridged(cast, viewer_a(), |_| PlayerAction::Pass {});
    let done = bridged(&step, viewer_b(), |_| PlayerAction::Pass {});
    assert_eq!(done.execution().life_total(A), Some(&22.into()));
    assert_eq!(
        done.execution()
            .window()
            .cards()
            .get(object(&done, 1))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(A)
    );
}

#[test]
#[ignore = "requires source-qualified creature vocabulary"]
fn suspend_projects_only_legal_targets_and_replays_the_cast_during_resolution() {
    check_triggered_exile_cast(false);
}

#[test]
#[ignore = "requires source-qualified creature vocabulary"]
fn rebound_projects_its_own_targeted_cast_and_replays_both_resolutions() {
    check_triggered_exile_cast(true);
}
fn check_triggered_exile_cast(rebound: bool) {
    use spellwake_engine::{
        combat::CombatDecision,
        game::{DecisionReply, RuleFrame},
        priority::PriorityPhase,
        program::ExileAction,
        stack_window::WindowPhase,
    };
    let mut spell = instant(
        BodyTarget::SINGLE_PERMANENT,
        vec![Instruction::ZoneOp(Box::new(
            spellwake_engine::toolbox::ZoneOpSpec::move_all(
                spellwake_engine::toolbox::ObjectQuery::Targets,
                spellwake_engine::toolbox::ZoneDest::Hand,
            ),
        ))],
    );
    if rebound {
        spell
            .printed_keywords
            .insert(spellwake_engine::characteristics::KeywordAbility::Rebound);
    } else {
        spell.exile_action = Some(ExileAction::Suspend {
            counters: 1,
            price: ManaCost::free(),
        });
    }
    let thing = Program::artifact(None, vec![]);
    let mut cards = vec![
        card(1, A, ObjectDestination::Hand, spell),
        card(
            2,
            B,
            ObjectDestination::Battlefield { controller: B },
            thing.clone(),
        ),
        card(3, B, ObjectDestination::LibraryBottom, thing.clone()),
        card(4, A, ObjectDestination::LibraryBottom, thing.clone()),
    ];
    if rebound {
        cards.push(card(
            5,
            B,
            ObjectDestination::Battlefield { controller: B },
            thing,
        ));
    }
    let base = main_state(cards);
    let mut state = if rebound {
        let cast = bridged(&base, viewer_a(), |scope| PlayerAction::CastTargeted {
            source: scope
                .issue(NativeReference::Object(object(&base, 1)))
                .unwrap(),
            target: PlayerTarget::Object {
                handle: scope
                    .issue(NativeReference::Object(object(&base, 5)))
                    .unwrap(),
            },
            payment: None,
        });
        let passed = bridged(&cast, viewer_a(), |_| PlayerAction::Pass {});
        bridged(&passed, viewer_b(), |_| PlayerAction::Pass {})
    } else {
        bridged(&base, viewer_a(), |scope| PlayerAction::Suspend {
            source: scope
                .issue(NativeReference::Object(object(&base, 1)))
                .unwrap(),
            payment: None,
        })
    };
    let exiled = object(&state, 1);
    assert_eq!(
        state.execution().time_counters().get(&exiled).cloned(),
        (!rebound).then(|| 1.into())
    );
    for _ in 0..100 {
        let (actor, command) = if let Some(decision) = state.pending_decision() {
            let choice = match decision.frame() {
                RuleFrame::OptionalEffect(_) => break,
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(vec![])
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(vec![])
                }
                other => panic!("unexpected {other:?}"),
            };
            (
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice,
                },
            )
        } else {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                state.execution().window().phase()
            else {
                panic!("expected priority");
            };
            (holder, GameCommand::Pass)
        };
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command,
            })
            .unwrap()
            .into_state();
    }
    assert!(
        scope(&state, viewer_b())
            .project(&metadata(), &Display::default())
            .unwrap()
            .decisions
            .is_empty()
    );
    let cast = bridged(&state, viewer_a(), |access| {
        let snap = access.project(&metadata(), &Display::default()).unwrap();
        let decision = &snap.decisions[0];
        let (spell, target_required, targets) = match &decision.domain {
            PlayerDomain::SuspendedCast {
                target_slots: _,
                allows_x: _,
                spell,
                target_required,
                targets,
            } if !rebound => (spell, target_required, targets),
            PlayerDomain::ReboundCast {
                target_slots: _,
                allows_x: _,
                spell,
                target_required,
                targets,
            } if rebound => (spell, target_required, targets),
            _ => panic!("expected exile cast opportunity"),
        };
        assert!(spell == &access.issue(NativeReference::Object(exiled)).unwrap());
        assert!(target_required);
        let target = PlayerTarget::Object {
            handle: access
                .issue(NativeReference::Object(object(&state, 2)))
                .unwrap(),
        };
        assert!(targets.as_slice() == std::slice::from_ref(&target));
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: if rebound {
                PlayerChoice::ReboundCast {
                    slot_targets: vec![],
                    target_division: vec![],
                    face: None,
                    adventure: false,
                    chosen_x: None,
                    target: Some(target),
                    payment: None,
                    resources: vec![],
                    additional: vec![],
                }
            } else {
                PlayerChoice::SuspendCast {
                    slot_targets: vec![],
                    target_division: vec![],
                    face: None,
                    adventure: false,
                    chosen_x: None,
                    target: Some(target),
                    payment: None,
                    resources: vec![],
                    additional: vec![],
                }
            },
        }
    });
    let a_pass = bridged(&cast, viewer_a(), |_| PlayerAction::Pass {});
    let done = bridged(&a_pass, viewer_b(), |_| PlayerAction::Pass {});
    for (id, zone) in [(1, ObjectZone::Graveyard(A)), (2, ObjectZone::Hand(B))] {
        assert_eq!(
            done.execution()
                .window()
                .cards()
                .get(object(&done, id))
                .unwrap()
                .zone(),
            zone
        );
    }
}

#[test]
#[ignore = "requires retained source-qualified vocabulary"]
fn cast_bestowed_replays_its_target_and_projects_the_aura_to_both_seats() {
    use spellwake_engine::program::{CardType, ConditionalCastCost};
    let mut bestow = Program::creature(Some(ManaCost::free()), 2.into(), 3.into(), BTreeSet::new());
    bestow.card_types.insert(CardType::Enchantment);
    bestow.conditional_cost = Some(ConditionalCastCost::Bestow {
        mana: ManaCost::free(),
        x_symbols: 0,
        extra_costs: Vec::new(),
    });
    let host = Program::creature(None, 3.into(), 3.into(), BTreeSet::new());
    let state = main_state(vec![
        card(1, A, ObjectDestination::Hand, bestow),
        card(2, B, ObjectDestination::Battlefield { controller: B }, host),
    ]);
    let cast = bridged(&state, viewer_a(), |view| PlayerAction::CastWithResources {
        face: None,
        adventure: false,
        hybrid_choices: Vec::new(),
        fixed_targets: vec![],
        chosen_x: None,
        permanent_targets: vec![],
        slot_targets: vec![],
        target_division: vec![],
        modes: vec![],
        source: view
            .issue(NativeReference::Object(object(&state, 1)))
            .unwrap(),
        target: Some(PlayerTarget::Object {
            handle: view
                .issue(NativeReference::Object(object(&state, 2)))
                .unwrap(),
        }),
        use_alternative: true,
        payment: None,
        additional: vec![],
        intent: None,
        gift_recipient_seat_id: None,
        sticker_kicker: false,
        resources: vec![],
    });
    let first = bridged(&cast, viewer_a(), |_| PlayerAction::Pass {});
    let done = bridged(&first, viewer_b(), |_| PlayerAction::Pass {});
    for viewer in [viewer_a(), viewer_b()] {
        for (state, attached) in [(&cast, false), (&done, true)] {
            let seen = scope(state, viewer)
                .project(&metadata(), &Display::default())
                .unwrap();
            let aura = seen
                .visible_objects
                .iter()
                .find(|object| object.bestowed)
                .unwrap();
            assert_eq!(aura.attached_to.is_some(), attached);
            assert_eq!(
                seen.visible_objects.iter().filter(|o| o.bestowed).count(),
                1
            );
        }
    }
}

#[test]
#[ignore = "requires explicitly supplied genuine vocabulary"]
fn both_seats_see_player_speed_and_its_sourceless_stack_ability() {
    use spellwake_engine::characteristics::KeywordAbility;
    let mut engines = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    engines
        .printed_keywords
        .insert(KeywordAbility::StartYourEngines);
    let start = main_state(vec![
        card(
            1,
            A,
            ObjectDestination::Battlefield { controller: A },
            engines,
        ),
        card(
            2,
            A,
            ObjectDestination::Hand,
            instant(
                BodyTarget::SINGLE_PLAYER,
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::lose(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            spellwake_engine::program::ResolvingPlayer::TargetPlayer,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        ),
    ]);
    let cast = bridged(&start, viewer_a(), |view| PlayerAction::CastTargeted {
        source: view
            .issue(NativeReference::Object(object(&start, 2)))
            .unwrap(),
        target: PlayerTarget::Seat {
            seat_id: viewer_b(),
        },
        payment: None,
    });
    let resolve = |state: &GameState| {
        let first = bridged(state, viewer_a(), |_| PlayerAction::Pass {});
        bridged(&first, viewer_b(), |_| PlayerAction::Pass {})
    };
    let trigger = resolve(&cast);
    let done = resolve(&trigger);
    for viewer in [viewer_a(), viewer_b()] {
        for (state, speed) in [(&trigger, 1), (&done, 2)] {
            let seen = scope(state, viewer)
                .project(&metadata(), &Display::default())
                .unwrap();
            assert_eq!(
                seen.players
                    .iter()
                    .find(|s| s.seat_id == viewer_a())
                    .unwrap()
                    .speed,
                speed
            );
            assert_eq!(
                seen.players
                    .iter()
                    .find(|s| s.seat_id == viewer_b())
                    .unwrap()
                    .speed,
                0
            );
            if speed == 1 {
                let [entry] = seen.stack.as_slice() else {
                    panic!("one inherent trigger");
                };
                assert_eq!(entry.label, "Increase speed");
                assert!(entry.source_object.is_none());
            } else {
                assert!(seen.stack.is_empty());
            }
        }
    }
}

#[test]
#[ignore = "requires retained source-qualified vocabulary"]
fn live_priority_holder_projects_authoritative_cast_offers_and_validates_invariants() {
    use spellwake_engine::{
        land::LandType,
        mana::{ManaCost, ManaType},
    };
    struct OfferDisplay {
        inner: Display,
    }
    impl NativeDisplaySource for OfferDisplay {
        fn scope(&self) -> NativeDisplayScope {
            self.inner.scope()
        }
        fn context(&self) -> &spellwake_engine::game::GameContext {
            self.inner.context()
        }
        fn object(
            &self,
            _object: &GameObject,
            definition: &Program,
        ) -> Result<NativeObjectDisplay, NativeProjectionError> {
            let is_land = definition.has_type(spellwake_engine::program::CardType::Land);
            Ok(NativeObjectDisplay {
                definition_id: None,
                printing_id: None,
                custom_card_revision_id: None,
                characteristics: if is_land {
                    PlayerCharacteristics {
                        name: "Mountain".into(),
                        type_line: "Basic Land - Mountain".into(),
                        rules_text: "{T}: Add {R}.".into(),
                        mana_cost: None,
                        printed_power: None,
                        printed_toughness: None,
                        printed_loyalty: None,
                        printed_defense: None,
                    }
                } else {
                    PlayerCharacteristics {
                        name: "Lightning Bolt".into(),
                        type_line: "Instant".into(),
                        rules_text: "Lightning Bolt deals 3 damage to target player.".into(),
                        mana_cost: Some("{R}".into()),
                        printed_power: None,
                        printed_toughness: None,
                        printed_loyalty: None,
                        printed_defense: None,
                    }
                },
            })
        }
        fn ability(
            &self,
            object: &GameObject,
            current: &ObjectCharacteristics,
            ability: NativeAbilityReference,
        ) -> Result<String, NativeProjectionError> {
            self.inner.ability(object, current, ability)
        }
        fn stack(
            &self,
            entry: &StackEntry,
            body: Option<&ExecutableBody>,
            bindings: Option<&ExecutionBindings>,
        ) -> Result<String, NativeProjectionError> {
            self.inner.stack(entry, body, bindings)
        }
        fn token_preview(
            &self,
            preview: &TokenEntryPreview,
        ) -> Result<String, NativeProjectionError> {
            self.inner.token_preview(preview)
        }
        fn trigger(&self, instance: &WaitingInstance) -> Result<String, NativeProjectionError> {
            self.inner.trigger(instance)
        }
        fn prevention_attempt(
            &self,
            domain: &spellwake_engine::effects::DamageAllocationDomain,
        ) -> Result<String, NativeProjectionError> {
            self.inner.prevention_attempt(domain)
        }
    }

    let burn = Program::instant(
        ManaCost::one(ManaType::Red),
        ExecutableBody::new(
            BodyTarget::SINGLE_PLAYER,
            vec![Instruction::AdjustLife(Box::new(
                spellwake_engine::toolbox::AdjustLifeSpec::lose(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::TargetPlayer,
                    ),
                    spellwake_engine::program::ValueExpr::literal(3),
                ),
            ))],
        ),
    );
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, burn),
        card(
            3,
            A,
            ObjectDestination::Hand,
            Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
        ),
        card(
            2,
            A,
            ObjectDestination::Battlefield { controller: A },
            Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
        ),
    ]);
    let display = OfferDisplay {
        inner: Display::default(),
    };

    let mut view_a = scope(&source, viewer_a());
    let projected_a = view_a.project_with_facts(&metadata(), &display).unwrap();
    let facts_a = projected_a
        .facts(source.execution().creature_vocabulary())
        .unwrap();
    let snap_a = projected_a.snapshot();
    snap_a.validate(&facts_a).unwrap();

    let spell_handle = view_a
        .issue(NativeReference::Object(object(&source, 1)))
        .unwrap();
    let land_handle = view_a
        .issue(NativeReference::Object(object(&source, 2)))
        .unwrap();
    let playable_land = view_a
        .issue(NativeReference::Object(object(&source, 3)))
        .unwrap();
    assert!(snap_a.land_play_offers == Some(vec![playable_land]));
    let offers = snap_a
        .cast_offers
        .as_ref()
        .expect("live priority holder receives cast_offers");
    assert_eq!(offers.len(), 1);
    assert!(offers[0].source == spell_handle);
    assert_eq!(offers[0].cost, "{R}");
    assert!(offers[0].taps.len() == 1 && offers[0].taps[0].source == land_handle);
    let tap = &offers[0].taps[0];
    let mana = snap_a
        .visible_objects
        .iter()
        .find(|object| object.handle == tap.source)
        .unwrap()
        .abilities
        .iter()
        .find(|ability| ability.handle == tap.ability)
        .unwrap();
    assert_eq!(mana.can_activate, Some(true));
    assert_eq!(serde_json::to_value(mana).unwrap()["canActivate"], true);
    let mut inconsistent = snap_a.clone();
    let mana = inconsistent
        .visible_objects
        .iter_mut()
        .flat_map(|object| &mut object.abilities)
        .find(|ability| ability.handle == tap.ability)
        .unwrap();
    mana.can_activate = Some(false);
    assert!(inconsistent.validate(&facts_a).is_err());
    assert!(offers[0].pay_sources == vec![land_handle]);
    let mut bad_tap = snap_a.clone();
    bad_tap.cast_offers.as_mut().unwrap()[0].taps[0].ability = spell_handle.clone();
    assert!(bad_tap.validate(&facts_a).is_err());
    assert!(offers[0].payment.is_some());
    assert!(
        offers[0]
            .targets
            .as_ref()
            .is_some_and(|targets| targets.contains(&PlayerTarget::Seat {
                seat_id: viewer_b()
            }))
    );

    // Non-priority viewer must not receive cast offers.
    let snap_b = scope(&source, viewer_b())
        .project(&metadata(), &display)
        .unwrap();
    assert!(snap_b.cast_offers.is_none());
    assert!(snap_b.land_play_offers.is_none());
    assert!(
        snap_b
            .visible_objects
            .iter()
            .flat_map(|object| &object.abilities)
            .all(|ability| ability.can_activate.is_none())
    );

    let mut bad_land = snap_a.clone();
    bad_land.land_play_offers = Some(vec![
        PlayerHandle::try_from("unknown-land".to_owned()).unwrap(),
    ]);
    assert!(bad_land.validate(&facts_a).is_err());

    // Snapshot validation rejects forged/invalid cast offers.
    let mut dup = snap_a.clone();
    dup.cast_offers.as_mut().unwrap().push(offers[0].clone());
    assert!(dup.validate(&facts_a).is_err());

    let mut bad_source = snap_a.clone();
    bad_source.cast_offers.as_mut().unwrap()[0].source =
        PlayerHandle::try_from("unknown-source".to_owned()).unwrap();
    assert!(bad_source.validate(&facts_a).is_err());

    let mut bad_pay = snap_a.clone();
    bad_pay.cast_offers.as_mut().unwrap()[0].pay_sources =
        vec![PlayerHandle::try_from("unknown-land".to_owned()).unwrap()];
    assert!(bad_pay.validate(&facts_a).is_err());

    let mut bad_target = snap_a.clone();
    bad_target.cast_offers.as_mut().unwrap()[0].targets = Some(vec![PlayerTarget::Object {
        handle: PlayerHandle::try_from("unknown-target".to_owned()).unwrap(),
    }]);
    assert!(bad_target.validate(&facts_a).is_err());
}

#[test]
fn phase4_dredge_draw_replacement_projects_and_roundtrips() {
    let gain_one = || {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(
                spellwake_engine::toolbox::AdjustLifeSpec::gain(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::program::ValueExpr::literal(1),
                ),
            ))],
        )
    };
    let mut dredger = Program::sorcery(ManaCost::free(), gain_one());
    dredger.dredge = Some(2);
    let draw_spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::DrawCards(Box::new(
                spellwake_engine::toolbox::DrawCardsSpec::simple(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::program::ValueExpr::literal(1),
                ),
            ))],
        ),
    );
    let state = main_state(vec![
        card(1, A, ObjectDestination::Hand, draw_spell),
        card(2, A, ObjectDestination::Graveyard, dredger),
        card(
            3,
            A,
            ObjectDestination::LibraryTop,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        card(
            4,
            A,
            ObjectDestination::LibraryTop,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        card(
            5,
            A,
            ObjectDestination::LibraryTop,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let cast = bridged(&state, viewer_a(), |v| PlayerAction::CastUntargeted {
        source: v.issue(NativeReference::Object(object(&state, 1))).unwrap(),
        payment: None,
    });
    let pass_a = bridged(&cast, viewer_a(), |_| PlayerAction::Pass {});
    let waiting = bridged(&pass_a, viewer_b(), |_| PlayerAction::Pass {});

    // Previously crashed with InvalidReference on DrawLandKind(None) for Dredge.
    let mut view = scope(&waiting, viewer_a());
    let projected = view
        .project_with_facts(&metadata(), &Display::default())
        .unwrap();
    let facts = projected
        .facts(waiting.execution().creature_vocabulary())
        .unwrap();
    let snap = projected.snapshot();
    snap.validate(&facts).unwrap();
    let [decision] = snap.decisions.as_slice() else {
        panic!("expected one dredge decision");
    };
    let PlayerDomain::Options { options, .. } = &decision.domain else {
        panic!("expected Options domain for Dredge");
    };
    assert_eq!(options.len(), 2, "expected Draw normally + Dredge option");

    // 1. Decline dredging ("Draw normally") and verify input_codec roundtrip.
    let draw_opt = options
        .iter()
        .find(|o| o.label.contains("Draw"))
        .expect("Draw normally option");
    let decline_cmd = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Option {
                option: draw_opt.handle.clone(),
            },
        },
    );
    let declined = view.propose(&decline_cmd).unwrap();
    super::input_codec::verify(&view, &declined);
    assert_eq!(
        declined
            .candidate()
            .state()
            .execution()
            .window()
            .cards()
            .get(object(declined.candidate().state(), 2))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(A)
    );

    // 2. Accept dredging and verify input_codec roundtrip.
    let dredge_opt = options
        .iter()
        .find(|o| o.label.contains("Dredge"))
        .expect("Dredge option");
    let dredge_cmd = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Option {
                option: dredge_opt.handle.clone(),
            },
        },
    );
    let dredged = view.propose(&dredge_cmd).unwrap();
    super::input_codec::verify(&view, &dredged);
    assert_eq!(
        dredged
            .candidate()
            .state()
            .execution()
            .window()
            .cards()
            .get(object(dredged.candidate().state(), 2))
            .unwrap()
            .zone(),
        ObjectZone::Hand(A)
    );
}

#[test]
fn phase4_cycle_with_x_translates_and_roundtrips() {
    let ab_id = spellwake_engine::activated::ActivatedAbilityId(1);
    let mut cycler = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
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
    );
    cycler
        .activated
        .push(spellwake_engine::activated::ActivatedAbility::cycling(
            ab_id,
            ManaCost::free(),
        ));
    cycler.activation_tables.x_mana_symbols.insert(ab_id, 1);

    let seed = spellwake_engine::setup::GameSeed::with_uniform_life(
        vec![A, B],
        A,
        vec![
            card(1, A, ObjectDestination::Hand, cycler),
            card(
                2,
                A,
                ObjectDestination::LibraryTop,
                Program::land(BTreeSet::from([LandType::Island]), vec![]),
            ),
        ],
        vec![],
        vec![spellwake_engine::mana::FloatingMana {
            player: A,
            mana_type: ManaType::Blue,
            amount: 2.into(),
        }],
        20.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    let state = GameState::initialize_scheduled(
        spellwake_engine::game::GameId(91),
        fixture::context(&seed.creature_vocabulary),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: spellwake_engine::turn::Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();

    let mut caller = scope(&state, viewer_a());
    let snap = caller.project(&metadata(), &Display::default()).unwrap();
    let hand = snap
        .visible_objects
        .iter()
        .find(|o| !o.abilities.is_empty())
        .expect("cycler in hand");
    let ability = hand
        .abilities
        .iter()
        .find(|a| a.kind == PlayerAbilityKind::Cycling)
        .expect("cycling ability");

    let req = command(
        &caller,
        PlayerAction::Cycle {
            source: hand.handle.clone(),
            ability: ability.handle.clone(),
            chosen_x: Some(crate::player_wire::RulesCount::try_from("2".to_owned()).unwrap()),
            payment: Some(PlayerPayment {
                spend: vec![crate::player_wire::ManaSpend {
                    color: crate::player_wire::ManaColor::Blue,
                    amount: crate::player_wire::RulesCount::try_from("2".to_owned()).unwrap(),
                }],
                from_lots: std::collections::BTreeMap::new(),
                restricted_mana: Vec::new(),
                exile_cast_type: None,
                graveyard_permission: None,
                alternative_cost_source: None,
                use_granted_flashback: false,
            }),
        },
    );
    let proposed = caller.propose(&req).unwrap();
    super::input_codec::verify(&caller, &proposed);
    let next = proposed.candidate().state();
    assert_eq!(
        next.execution()
            .window()
            .cards()
            .get(object(next, 1))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(A)
    );
}

#[test]
#[ignore = "requires explicitly supplied genuine vocabulary"]
fn assist_routes_spending_to_the_helper_and_binds_the_remaining_price() {
    use spellwake_engine::{
        mana::FloatingMana,
        turn::{Step, TurnStart},
    };
    let mut spell = Program::sorcery(
        ManaCost::generic(3.into()),
        ExecutableBody::new(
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
    );
    spell.assist = true;
    let mut input = seed(vec![card(1, A, ObjectDestination::Hand, spell)]);
    input.mana = vec![
        FloatingMana {
            player: A,
            mana_type: ManaType::Blue,
            amount: 1.into(),
        },
        FloatingMana {
            player: B,
            mana_type: ManaType::Blue,
            amount: 2.into(),
        },
    ];
    let state = GameState::initialize_scheduled(
        GameId(90),
        context(&input.creature_vocabulary),
        input,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let requested = bridged(&state, viewer_a(), |caller| {
        PlayerAction::CastWithResources {
            source: caller
                .issue(NativeReference::Object(object(&state, 1)))
                .unwrap(),
            intent: Some(PlayerCastIntent {
                assistant_seat_id: Some(viewer_b()),
                open_mana_window: true,
                ..Default::default()
            }),
            target: None,
            payment: None,
            resources: vec![],
            face: None,
            adventure: false,
            hybrid_choices: vec![],
            fixed_targets: vec![],
            permanent_targets: vec![],
            slot_targets: vec![],
            target_division: vec![],
            chosen_x: None,
            modes: vec![],
            use_alternative: false,
            additional: vec![],
            gift_recipient_seat_id: None,
            sticker_kicker: false,
        }
    });
    let decision = |state: &GameState, viewer| {
        scope(state, viewer)
            .project(&metadata(), &Display::default())
            .unwrap()
            .decisions
    };
    assert!(decision(&requested, viewer_a()).is_empty());
    let choice = decision(&requested, viewer_b()).remove(0);
    assert!(
        matches!(&choice.domain,PlayerDomain::Payment{total,up_to:true,..} if total.as_rules_integer()==&3.into())
    );
    // Decision handles are local to the scope that issued them.
    let handle = |view: &mut NativeScope<'_>| {
        view.project(&metadata(), &Display::default())
            .unwrap()
            .decisions
            .remove(0)
            .decision
    };
    let declined = bridged(&requested, viewer_b(), |view| PlayerAction::Choose {
        decision: handle(view),
        response: PlayerChoice::Decline {},
    });
    assert!(
        matches!(&decision(&declined,viewer_a())[0].domain,PlayerDomain::Payment{total,up_to:false,..} if total.as_rules_integer()==&3.into())
    );
    let pay = |amount: &str| PlayerChoice::Pay {
        payment: PlayerPayment {
            spend: vec![crate::player_wire::ManaSpend {
                color: ManaColor::Blue,
                amount: RulesCount::try_from(amount.to_owned()).unwrap(),
            }],
            from_lots: Default::default(),
            restricted_mana: vec![],
            exile_cast_type: None,
            graveyard_permission: None,
            alternative_cost_source: None,
            use_granted_flashback: false,
        },
    };
    let approved = bridged(&requested, viewer_b(), |view| PlayerAction::Choose {
        decision: handle(view),
        response: pay("2"),
    });
    assert!(decision(&approved, viewer_b()).is_empty());
    let remaining = decision(&approved, viewer_a()).remove(0);
    assert!(
        matches!(&remaining.domain,PlayerDomain::Payment{total,up_to:false,..} if total.as_rules_integer()==&1.into())
    );
    let cast = bridged(&approved, viewer_a(), |view| PlayerAction::Choose {
        decision: handle(view),
        response: pay("1"),
    });
    assert!(cast.pending_decision().is_none());
    for seat in [A, B] {
        assert_eq!(
            cast.execution().unrestricted_mana(seat, ManaType::Blue),
            0.into()
        );
    }
}

#[test]
fn phase4_gift_cast_with_resources_translates_gift_recipient() {
    let mut gift_spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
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
    );
    gift_spell.gift = Some(spellwake_engine::program::GiftKind::Card);

    let state = main_state(vec![
        card(1, A, ObjectDestination::Hand, gift_spell),
        card(
            2,
            B,
            ObjectDestination::LibraryTop,
            Program::land(BTreeSet::from([LandType::Plains]), vec![]),
        ),
    ]);
    let mut caller = scope(&state, viewer_a());
    let source = caller
        .issue(NativeReference::Object(object(&state, 1)))
        .unwrap();
    let req = command(
        &caller,
        PlayerAction::CastWithResources {
            adventure: false,
            face: None,
            hybrid_choices: Vec::new(),
            fixed_targets: Vec::new(),
            permanent_targets: Vec::new(),
            slot_targets: Vec::new(),
            target_division: Vec::new(),
            chosen_x: None,
            modes: Vec::new(),
            use_alternative: false,
            additional: Vec::new(),
            intent: None,
            gift_recipient_seat_id: Some(viewer_b()),
            sticker_kicker: false,
            source,
            target: None,
            payment: None,
            resources: Vec::new(),
        },
    );
    let proposed = caller.propose(&req).unwrap();
    super::input_codec::verify(&caller, &proposed);
    let after_a = bridged(proposed.candidate().state(), viewer_a(), |_| {
        PlayerAction::Pass {}
    });
    let resolved = bridged(&after_a, viewer_b(), |_| PlayerAction::Pass {});
    // Opponent B drew a card from the promised Gift of a card.
    assert_eq!(
        resolved
            .execution()
            .window()
            .cards()
            .get(object(&resolved, 2))
            .unwrap()
            .zone(),
        ObjectZone::Hand(B)
    );
}

fn team_binding(state: &GameState, roster: &[(Uuid, SeatId)], viewer: Uuid) -> NativeBinding {
    NativeBinding::new(
        context_id(),
        state.basis().clone(),
        roster
            .iter()
            .map(|&(seat_id, native_seat)| NativeSeatBinding {
                seat_id,
                native_seat,
            })
            .collect(),
        viewer,
    )
    .expect("valid team binding")
}

#[test]
fn shared_team_terminal_derivation_covers_2hg_and_3hg_all_causes() {
    use crate::match_history::Outcome;
    use spellwake_engine::{
        setup::{GameSeed, StartingLife},
        variants::{TableVariant, TeamId},
    };
    let u0 = Uuid::from_u128(0x8050_0001);
    let u1 = Uuid::from_u128(0x8050_0002);
    let u2 = Uuid::from_u128(0x8050_0003);
    let u3 = Uuid::from_u128(0x8050_0004);
    let u4 = Uuid::from_u128(0x8050_0005);
    let u5 = Uuid::from_u128(0x8050_0006);
    let (s0, s1, s2, s3, s4, s5) = (
        SeatId(0),
        SeatId(1),
        SeatId(2),
        SeatId(3),
        SeatId(4),
        SeatId(5),
    );
    let roster_2hg = [(u0, s0), (u1, s1), (u2, s2), (u3, s3)];
    let teams_2hg = BTreeMap::from([
        (s0, TeamId(0)),
        (s1, TeamId(0)),
        (s2, TeamId(1)),
        (s3, TeamId(1)),
    ]);

    // 1. 2HG CheckedLosses (Team 1 at 0 life -> Team 0 wins).
    let mut seed_2hg = GameSeed::with_uniform_life(
        vec![s0, s1, s2, s3],
        s0,
        vec![],
        vec![],
        vec![],
        30.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    seed_2hg.table_variant = TableVariant::TwoHeadedGiant;
    seed_2hg.seat_teams = teams_2hg.clone();
    seed_2hg.life = vec![
        StartingLife {
            player: s0,
            total: 30.into(),
        },
        StartingLife {
            player: s1,
            total: 30.into(),
        },
        StartingLife {
            player: s2,
            total: 0.into(),
        },
        StartingLife {
            player: s3,
            total: 0.into(),
        },
    ];
    let checked_2hg = GameState::initialize(
        GameId(80510),
        fixture::context(&seed_2hg.creature_vocabulary),
        seed_2hg,
    )
    .unwrap()
    .into_state();
    let term_checked =
        NativeTerminal::derive(&checked_2hg, &team_binding(&checked_2hg, &roster_2hg, u0))
            .unwrap()
            .expect("2HG checked-loss terminal");
    assert_eq!(term_checked.outcome(), Outcome::Win);
    assert_eq!(term_checked.winner_seat_ids(), &[u0, u1]);
    assert_eq!(
        term_checked
            .losing_seat_ids()
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([u2, u3])
    );
    assert_eq!(term_checked.reason(), "native_checked_losses");

    // 2. 2HG Conceded (s2 concedes -> Team 1 loses, Team 0 wins).
    let mut live_seed_2hg = GameSeed::with_uniform_life(
        vec![s0, s1, s2, s3],
        s0,
        vec![],
        vec![],
        vec![],
        30.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    live_seed_2hg.table_variant = TableVariant::TwoHeadedGiant;
    live_seed_2hg.seat_teams = teams_2hg.clone();
    let live_2hg = GameState::initialize_scheduled(
        GameId(80511),
        fixture::context(&live_seed_2hg.creature_vocabulary),
        live_seed_2hg,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: spellwake_engine::turn::Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let conceded_2hg = live_2hg
        .advance(GameInput {
            basis: live_2hg.basis().clone(),
            actor: s2,
            command: GameCommand::Concede,
        })
        .unwrap()
        .into_state();
    let term_conceded =
        NativeTerminal::derive(&conceded_2hg, &team_binding(&conceded_2hg, &roster_2hg, u0))
            .unwrap()
            .expect("2HG concession terminal");
    assert_eq!(term_conceded.outcome(), Outcome::Win);
    assert_eq!(term_conceded.winner_seat_ids(), &[u0, u1]);
    assert_eq!(
        term_conceded
            .losing_seat_ids()
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([u2, u3])
    );
    assert_eq!(term_conceded.reason(), "native_concession");

    // 3. 2HG WonByEffect (non-lead teammate s1 wins by effect -> both s0 and s1 win).
    let win_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec {
                    players: spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    op: spellwake_engine::toolbox::PlayerMutation::GameOutcome(
                        spellwake_engine::toolbox::PlayerGameOutcome::Win,
                    ),
                },
            ))],
        ),
    );
    let mut effect_seed_2hg = GameSeed::with_uniform_life(
        vec![s0, s1, s2, s3],
        s0,
        vec![card(1, s1, ObjectDestination::Hand, win_spell)],
        vec![],
        vec![],
        30.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    effect_seed_2hg.table_variant = TableVariant::TwoHeadedGiant;
    effect_seed_2hg.seat_teams = teams_2hg;
    let mut effect_2hg = GameState::initialize_scheduled(
        GameId(80512),
        fixture::context(&effect_seed_2hg.creature_vocabulary),
        effect_seed_2hg,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: spellwake_engine::turn::Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let win_obj = object(&effect_2hg, 1);
    effect_2hg = effect_2hg
        .advance(GameInput {
            basis: effect_2hg.basis().clone(),
            actor: s1,
            command: GameCommand::CastUntargeted {
                spell: win_obj,
                payment: None,
            },
        })
        .unwrap()
        .into_state();
    for _ in 0..8 {
        if effect_2hg.conclusion().is_some() {
            break;
        }
        let holder = effect_2hg.execution().window().unpassed_priority_holders()[0];
        effect_2hg = effect_2hg
            .advance(GameInput {
                basis: effect_2hg.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    let term_effect =
        NativeTerminal::derive(&effect_2hg, &team_binding(&effect_2hg, &roster_2hg, u0))
            .unwrap()
            .expect("2HG WonByEffect terminal");
    assert_eq!(term_effect.outcome(), Outcome::Win);
    assert_eq!(term_effect.winner_seat_ids(), &[u0, u1]);
    assert_eq!(
        term_effect
            .losing_seat_ids()
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([u2, u3])
    );
    assert_eq!(term_effect.reason(), "native_won_by_effect");

    // 4. 3HG CheckedLosses and Conceded (3 winners + 3 losers = 6).
    let roster_3hg = [(u0, s0), (u1, s1), (u2, s2), (u3, s3), (u4, s4), (u5, s5)];
    let teams_3hg = BTreeMap::from([
        (s0, TeamId(0)),
        (s1, TeamId(0)),
        (s2, TeamId(0)),
        (s3, TeamId(1)),
        (s4, TeamId(1)),
        (s5, TeamId(1)),
    ]);
    let mut seed_3hg = GameSeed::with_uniform_life(
        vec![s0, s1, s2, s3, s4, s5],
        s0,
        vec![],
        vec![],
        vec![],
        45.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    seed_3hg.table_variant = TableVariant::ThreeHeadedGiant;
    seed_3hg.seat_teams = teams_3hg;
    let live_3hg = GameState::initialize_scheduled(
        GameId(80513),
        fixture::context(&seed_3hg.creature_vocabulary),
        seed_3hg,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: spellwake_engine::turn::Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let conceded_3hg = live_3hg
        .advance(GameInput {
            basis: live_3hg.basis().clone(),
            actor: s4,
            command: GameCommand::Concede,
        })
        .unwrap()
        .into_state();
    let term_3hg =
        NativeTerminal::derive(&conceded_3hg, &team_binding(&conceded_3hg, &roster_3hg, u0))
            .unwrap()
            .expect("3HG concession terminal");
    assert_eq!(term_3hg.outcome(), Outcome::Win);
    assert_eq!(term_3hg.winner_seat_ids(), &[u0, u1, u2]);
    assert_eq!(
        term_3hg
            .losing_seat_ids()
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([u3, u4, u5])
    );
    assert_eq!(term_3hg.reason(), "native_concession");
}

#[test]
fn shared_team_priority_projection_offers_and_clock_policy() {
    use spellwake_engine::{
        setup::GameSeed,
        variants::{TableVariant, TeamId},
    };
    let u0 = Uuid::from_u128(0x8051_0001);
    let u1 = Uuid::from_u128(0x8051_0002);
    let u2 = Uuid::from_u128(0x8051_0003);
    let u3 = Uuid::from_u128(0x8051_0004);
    let (s0, s1, s2, s3) = (SeatId(0), SeatId(1), SeatId(2), SeatId(3));
    let roster = [(u0, s0), (u1, s1), (u2, s2), (u3, s3)];
    let free_instant = || {
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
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
        )
    };
    let mut seed = GameSeed::with_uniform_life(
        vec![s0, s1, s2, s3],
        s0,
        vec![
            card(1, s0, ObjectDestination::Hand, free_instant()),
            card(2, s1, ObjectDestination::Hand, free_instant()),
        ],
        vec![],
        vec![],
        30.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    seed.table_variant = TableVariant::TwoHeadedGiant;
    seed.seat_teams = BTreeMap::from([
        (s0, TeamId(0)),
        (s1, TeamId(0)),
        (s2, TeamId(1)),
        (s3, TeamId(1)),
    ]);
    let state = GameState::initialize_scheduled(
        GameId(80520),
        fixture::context(&seed.creature_vocabulary),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: spellwake_engine::turn::Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();

    // 1. Initial Team 0 priority: both u0 and u1 are unpassed priority holders, both get cast
    //    offers, and the clock / AI scheduler attributes priority to the first unpassed seat u0.
    let b0 = team_binding(&state, &roster, u0);
    let b1 = team_binding(&state, &roster, u1);
    assert_eq!(
        super::clocks::waiting(&state, &b0).unwrap(),
        super::clocks::Waiting::Priority(u0)
    );
    let snap0 = NativeScope::new(&state, b0)
        .unwrap()
        .project(&metadata(), &Display::default())
        .unwrap();
    let snap1 = NativeScope::new(&state, b1)
        .unwrap()
        .project(&metadata(), &Display::default())
        .unwrap();
    assert_eq!(snap0.turn.as_ref().unwrap().active_seat_ids, vec![u0, u1]);
    assert_eq!(snap0.turn.as_ref().unwrap().priority_seat_ids, vec![u0, u1]);
    assert_eq!(snap0.cast_offers.as_ref().map(Vec::len), Some(1));
    assert_eq!(snap1.cast_offers.as_ref().map(Vec::len), Some(1));
    // Teammates may inspect each other's hands but may only cast their own card.
    for (snapshot, viewer) in [(&snap0, u0), (&snap1, u1)] {
        assert_eq!(snapshot.visible_objects.len(), 2);
        assert!(snapshot.players.iter().all(|p| p.shared_team_life));
        let source = &snapshot.cast_offers.as_ref().unwrap()[0].source;
        assert!(
            snapshot
                .visible_objects
                .iter()
                .any(|object| { object.owner_seat_id == viewer && &object.handle == source })
        );
    }
    for opponent in [u2, u3] {
        let view = NativeScope::new(&state, team_binding(&state, &roster, opponent))
            .unwrap()
            .project(&metadata(), &Display::default())
            .unwrap();
        assert!(view.visible_objects.is_empty());
        assert!(view.cast_offers.is_none());
    }

    // 2. Partial pass: u0 passes while u1 has not yet passed.
    let after_p0_pass = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: s0,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    let b0_partial = team_binding(&after_p0_pass, &roster, u0);
    let b1_partial = team_binding(&after_p0_pass, &roster, u1);
    // Clock attribution and AI acting seat advance to the remaining unpassed teammate u1.
    assert_eq!(
        super::clocks::waiting(&after_p0_pass, &b0_partial).unwrap(),
        super::clocks::Waiting::Priority(u1)
    );
    let mut scope0_partial = NativeScope::new(&after_p0_pass, b0_partial).unwrap();
    let snap0_partial = scope0_partial
        .project(&metadata(), &Display::default())
        .unwrap();
    let snap1_partial = NativeScope::new(&after_p0_pass, b1_partial)
        .unwrap()
        .project(&metadata(), &Display::default())
        .unwrap();
    // `priority_seat_ids` reports only unpassed seat u1 (so u0 cannot pass again)...
    assert_eq!(
        snap0_partial.turn.as_ref().unwrap().priority_seat_ids,
        vec![u1]
    );
    assert_eq!(
        snap1_partial.turn.as_ref().unwrap().priority_seat_ids,
        vec![u1]
    );
    // ...while u0 STILL receives cast offers because `window().has_priority(s0)` remains true!
    assert_eq!(snap0_partial.cast_offers.as_ref().map(Vec::len), Some(1));
    assert_eq!(snap1_partial.cast_offers.as_ref().map(Vec::len), Some(1));
    assert!(
        scope0_partial
            .propose(&command(&scope0_partial, PlayerAction::Pass {}))
            .is_err(),
        "already-passed teammate must not pass twice"
    );

    // 3. Action by already-passed teammate u0 succeeds and resets team passes.
    let cast_source = snap0_partial.cast_offers.as_ref().unwrap()[0]
        .source
        .clone();
    let proposed_cast = scope0_partial
        .propose(&command(
            &scope0_partial,
            PlayerAction::CastUntargeted {
                source: cast_source,
                payment: None,
            },
        ))
        .expect("already-passed teammate may still cast and reset team passes");
    let after_reset = proposed_cast.candidate().state().clone();
    let b0_reset = team_binding(&after_reset, &roster, u0);
    assert_eq!(
        super::clocks::waiting(&after_reset, &b0_reset).unwrap(),
        super::clocks::Waiting::Priority(u0)
    );
    let snap0_reset = NativeScope::new(&after_reset, b0_reset)
        .unwrap()
        .project(&metadata(), &Display::default())
        .unwrap();
    assert_eq!(
        snap0_reset.turn.as_ref().unwrap().priority_seat_ids,
        vec![u0, u1]
    );

    // 4. Both teammates pass -> priority and clock advance to opposing Team 1 (u2, u3).
    let after_s0 = after_reset
        .advance(GameInput {
            basis: after_reset.basis().clone(),
            actor: s0,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    let team1_prio = after_s0
        .advance(GameInput {
            basis: after_s0.basis().clone(),
            actor: s1,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    let b2_team1 = team_binding(&team1_prio, &roster, u2);
    assert_eq!(
        super::clocks::waiting(&team1_prio, &b2_team1).unwrap(),
        super::clocks::Waiting::Priority(u2)
    );
    let snap2_team1 = NativeScope::new(&team1_prio, b2_team1)
        .unwrap()
        .project(&metadata(), &Display::default())
        .unwrap();
    assert_eq!(
        snap2_team1.turn.as_ref().unwrap().priority_seat_ids,
        vec![u2, u3]
    );
}

#[test]
fn shared_team_staged_combat_decline_restarts_whole_team() {
    use spellwake_engine::{
        combat::AttackDeclaration,
        game::DecisionReply,
        setup::GameSeed,
        variants::{TableVariant, TeamId},
    };
    let u0 = Uuid::from_u128(0x8052_0001);
    let u1 = Uuid::from_u128(0x8052_0002);
    let u2 = Uuid::from_u128(0x8052_0003);
    let u3 = Uuid::from_u128(0x8052_0004);
    let (s0, s1, s2, s3) = (SeatId(0), SeatId(1), SeatId(2), SeatId(3));
    let roster = [(u0, s0), (u1, s1), (u2, s2), (u3, s3)];
    let roster_uuids = [u0, u1, u2, u3];
    let attacker_creature = || {
        Program::creature(None, 2.into(), 2.into(), BTreeSet::new())
            .with_printed_keywords([spellwake_engine::characteristics::KeywordAbility::Haste])
    };
    let mut seed = GameSeed::with_uniform_life(
        vec![s0, s1, s2, s3],
        s0,
        vec![
            card(
                1,
                s0,
                ObjectDestination::Battlefield { controller: s0 },
                attacker_creature(),
            ),
            card(
                2,
                s1,
                ObjectDestination::Battlefield { controller: s1 },
                attacker_creature(),
            ),
            card(
                3,
                s2,
                ObjectDestination::Battlefield { controller: s2 },
                attacker_creature(),
            ),
            card(
                4,
                s3,
                ObjectDestination::Battlefield { controller: s3 },
                attacker_creature(),
            ),
        ],
        vec![CardId(1), CardId(2), CardId(3), CardId(4)],
        vec![],
        30.into(),
        spellwake_engine::combat::CombatRules::UnrestrictedFreeForAll,
        fixture::vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    seed.table_variant = TableVariant::TwoHeadedGiant;
    seed.seat_teams = BTreeMap::from([
        (s0, TeamId(0)),
        (s1, TeamId(0)),
        (s2, TeamId(1)),
        (s3, TeamId(1)),
    ]);
    let mut state = GameState::initialize_scheduled(
        GameId(80530),
        fixture::context(&seed.creature_vocabulary),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: spellwake_engine::turn::Step::BeginningCombat,
        },
    )
    .unwrap()
    .into_state();
    // Pass through BeginningOfCombat so DeclareAttackers turn-based action opens P0's prompt.
    while state.pending_decision().is_none() {
        let actor = *state
            .execution()
            .window()
            .unpassed_priority_holders()
            .first()
            .expect("priority holder");
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("pass into declare attackers")
            .into_state();
    }
    // Before anything is staged, P0's projected Attackers domain must reject Decline.
    let mut scope0 = NativeScope::new(&state, team_binding(&state, &roster, u0)).unwrap();
    let snap0 = scope0.project(&metadata(), &Display::default()).unwrap();
    let decline_cmd0 = command(
        &scope0,
        PlayerAction::Choose {
            decision: snap0.decisions[0].decision.clone(),
            response: PlayerChoice::Decline {},
        },
    );
    assert!(
        snap0.decisions[0]
            .validate_response(&decline_cmd0, u0, &roster_uuids, &[])
            .is_err(),
        "Unstaged Attackers domain must reject Decline in Rust wire validator"
    );
    // P0 stages attacking with card 1.
    let dec_p0 = state.pending_decision().expect("P0 declare attackers");
    assert_eq!(dec_p0.chooser(), s0);
    let after_p0 = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: s0,
            command: GameCommand::Reply {
                decision: dec_p0.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: object(&state, 1),
                    defender: s2,
                    defending_planeswalker: None,
                }]),
            },
        })
        .expect("P0 stages attacker")
        .into_state();
    assert!(after_p0.execution().has_staged_team_combat_declarations());
    // Now P1 receives the DeclareAttackers decision through the native application bridge:
    // the projected domain must validate `PlayerChoice::Decline {}` and translate it to
    // `RedeclareAttackers`, restarting Team 0 back to P0!
    let mut scope1 = NativeScope::new(&after_p0, team_binding(&after_p0, &roster, u1)).unwrap();
    let snap1 = scope1.project(&metadata(), &Display::default()).unwrap();
    let decision_handle = snap1.decisions[0].decision.clone();
    let decline_cmd1 = command(
        &scope1,
        PlayerAction::Choose {
            decision: decision_handle,
            response: PlayerChoice::Decline {},
        },
    );
    snap1.decisions[0]
        .validate_response(&decline_cmd1, u1, &roster_uuids, &[])
        .expect(
            "Review v4 #2: Staged Attackers domain must validate Decline in Rust wire validator",
        );
    let proposed = scope1
        .propose(&decline_cmd1)
        .expect("Review v4 #2: native application must translate Decline into RedeclareAttackers for staged team combat");
    let restarted = proposed.candidate().state();
    assert_eq!(
        restarted
            .pending_decision()
            .expect("restarted P0 decision")
            .chooser(),
        s0
    );
    assert!(!restarted.execution().has_staged_team_combat_declarations());

    // Complete Team 0's attack and verify the exact same validated `allow_restart` + `Decline` flow for Blockers.
    let dec_p1 = after_p0.pending_decision().expect("P1 declare attackers");
    let mut blk_state = after_p0
        .advance(GameInput {
            basis: after_p0.basis().clone(),
            actor: s1,
            command: GameCommand::Reply {
                decision: dec_p1.id(),
                choice: DecisionReply::DeclareAttackers(vec![]),
            },
        })
        .expect("P1 finishes attack")
        .into_state();
    while blk_state.pending_decision().is_none() {
        let actor = *blk_state
            .execution()
            .window()
            .unpassed_priority_holders()
            .first()
            .expect("priority holder into blockers");
        blk_state = blk_state
            .advance(GameInput {
                basis: blk_state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("pass into declare blockers")
            .into_state();
    }
    let dec_p2 = blk_state.pending_decision().expect("P2 declare blockers");
    assert_eq!(dec_p2.chooser(), s2);
    let mut scope2 = NativeScope::new(&blk_state, team_binding(&blk_state, &roster, u2)).unwrap();
    let snap2 = scope2.project(&metadata(), &Display::default()).unwrap();
    let decline_cmd2 = command(
        &scope2,
        PlayerAction::Choose {
            decision: snap2.decisions[0].decision.clone(),
            response: PlayerChoice::Decline {},
        },
    );
    assert!(
        snap2.decisions[0]
            .validate_response(&decline_cmd2, u2, &roster_uuids, &[])
            .is_err(),
        "Unstaged Blockers domain must reject Decline in Rust wire validator"
    );
    let after_p2 = blk_state
        .advance(GameInput {
            basis: blk_state.basis().clone(),
            actor: s2,
            command: GameCommand::Reply {
                decision: dec_p2.id(),
                choice: DecisionReply::DeclareBlockers(vec![
                    spellwake_engine::combat::BlockDeclaration {
                        blocker: object(&blk_state, 3),
                        attacker: object(&blk_state, 1),
                    },
                ]),
            },
        })
        .expect("P2 stages blocker")
        .into_state();
    assert!(after_p2.execution().has_staged_team_combat_declarations());
    let mut scope3 = NativeScope::new(&after_p2, team_binding(&after_p2, &roster, u3)).unwrap();
    let snap3 = scope3.project(&metadata(), &Display::default()).unwrap();
    let blk_handle = snap3.decisions[0].decision.clone();
    let decline_cmd3 = command(
        &scope3,
        PlayerAction::Choose {
            decision: blk_handle,
            response: PlayerChoice::Decline {},
        },
    );
    snap3.decisions[0]
        .validate_response(&decline_cmd3, u3, &roster_uuids, &[])
        .expect(
            "Review v4 #2: Staged Blockers domain must validate Decline in Rust wire validator",
        );
    let proposed_blk = scope3.propose(&decline_cmd3).expect(
        "Review v4 #2: native application must translate Decline into whole-team block restart",
    );
    let restarted_blk = proposed_blk.candidate().state();
    assert_eq!(
        restarted_blk
            .pending_decision()
            .expect("restarted P2 blocker decision")
            .chooser(),
        s2
    );
    assert!(
        !restarted_blk
            .execution()
            .has_staged_team_combat_declarations()
    );
}

#[test]
#[ignore = "requires source-qualified creature vocabulary"]
fn private_search_cast_opens_real_payment_and_resumes_after_cancel_or_pay() {
    use spellwake_engine::program::LibrarySearch;
    let mut cycler = Program::artifact(Some(ManaCost::free()), vec![]);
    cycler.activated.push(ActivatedAbility::typecycling(
        ActivatedAbilityId(6),
        ManaCost::free(),
        LibrarySearch::land_subtype_to_hand(LandType::Island),
    ));
    let mut castable = Program::artifact(Some(ManaCost::generic(1.into())), vec![]);
    castable.cast_while_searching_library = true;

    let mut producer = Program::artifact(None, vec![]);
    producer.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed([(ManaType::Blue, 1.into())].into()),
    });
    let source = main_state(vec![
        card(1, A, ObjectDestination::Hand, cycler),
        card(
            2,
            A,
            ObjectDestination::LibraryBottom,
            Program::land(BTreeSet::from([LandType::Island]), vec![]),
        ),
        card(3, A, ObjectDestination::LibraryBottom, castable),
        card(
            4,
            A,
            ObjectDestination::Battlefield { controller: A },
            producer,
        ),
    ]);
    let mut caller = scope(&source, viewer_a());
    let initial = project_test(&mut caller).unwrap();
    let hand = initial
        .visible_objects
        .iter()
        .find(|o| caller.object(&o.handle).ok() == Some(object(&source, 1)))
        .unwrap();
    let ability = hand
        .abilities
        .iter()
        .find(|ab| ab.kind == PlayerAbilityKind::Cycling)
        .unwrap();
    let cycled = caller
        .propose(&command(
            &caller,
            PlayerAction::Cycle {
                source: hand.handle.clone(),
                ability: ability.handle.clone(),
                chosen_x: None,
                payment: None,
            },
        ))
        .unwrap();
    let first = bridged(cycled.candidate().state(), viewer_a(), |_| {
        PlayerAction::Pass {}
    });
    let pending = bridged(&first, viewer_b(), |_| PlayerAction::Pass {});
    let mut chooser = scope(&pending, viewer_a());
    let view = project_test(&mut chooser).unwrap();
    let PlayerDomain::LibrarySearch { cast_offers, .. } = &view.decisions[0].domain else {
        panic!()
    };
    let [cast] = cast_offers.as_slice() else {
        panic!("missing deferred search cast")
    };
    assert!(cast.payment.is_none());
    assert!(view.action_offers.is_empty());
    let mut observer = scope(&pending, viewer_b());
    let private = project_test(&mut observer).unwrap();
    assert!(private.decisions.is_empty());
    assert!(
        !private
            .visible_objects
            .iter()
            .any(|o| observer.object(&o.handle).ok() == Some(object(&pending, 3)))
    );
    let opening = command(
        &chooser,
        crate::native_game::legal_surface::search_announcement(&cast.source),
    );
    let staged = chooser.propose(&opening).unwrap();
    super::input_codec::verify(&chooser, &staged);
    let opened = staged.candidate().state();
    let mut payer = scope(opened, viewer_a());
    let bill = project_test(&mut payer).unwrap();
    let decision = &bill.decisions[0];
    assert!(
        matches!(&decision.domain, PlayerDomain::Payment {total, allow_decline:true, ..} if String::from(total.clone())=="1")
    );
    let cancel = payer
        .propose(&command(
            &payer,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Decline {},
            },
        ))
        .unwrap();
    super::input_codec::verify(&payer, &cancel);
    let interrupted = project_test(&mut scope(cancel.candidate().state(), viewer_a())).unwrap();
    assert!(
        matches!(&interrupted.decisions[0].domain,PlayerDomain::LibrarySearch{cast_offers, inspected,..} if cast_offers.len()==1 && inspected.len()==2)
    );
    let mana = bill
        .visible_objects
        .iter()
        .find(|o| payer.object(&o.handle).ok() == Some(object(opened, 4)))
        .unwrap();
    let tap = mana
        .abilities
        .iter()
        .find(|ab| ab.kind == PlayerAbilityKind::Mana && ab.can_activate == Some(true))
        .unwrap();
    let tapped = payer
        .propose(&command(
            &payer,
            PlayerAction::ActivateMana {
                source: mana.handle.clone(),
                ability: tap.handle.clone(),
            },
        ))
        .unwrap();
    super::input_codec::verify(&payer, &tapped);
    let mut ready = scope(tapped.candidate().state(), viewer_a());
    let funded = project_test(&mut ready).unwrap();
    let payment =
        serde_json::from_value(serde_json::json!({"spend":[{"color":"blue","amount":"1"}]}))
            .unwrap();
    let paid = ready
        .propose(&command(
            &ready,
            PlayerAction::Choose {
                decision: funded.decisions[0].decision.clone(),
                response: PlayerChoice::Pay { payment },
            },
        ))
        .unwrap();
    super::input_codec::verify(&ready, &paid);
    let after = paid.candidate().state();
    assert_eq!(after.execution().mana(A, ManaType::Blue), 0.into());
    let resumed = project_test(&mut scope(after, viewer_a())).unwrap();
    assert!(
        matches!(&resumed.decisions[0].domain,PlayerDomain::LibrarySearch{cast_offers, inspected,..} if cast_offers.is_empty() && inspected.len()==1)
    );
    if let Some(path) = std::env::var_os("SPELLWAKE_SEARCH_PAYMENT_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(&serde_json::json!({
            "view":view, "observer":private, "opening":opening, "bill":bill, "cancel":interrupted,
            "funded":funded, "resumed":resumed,
        })).unwrap()).unwrap();
    }
}
