//! Comprehensive movement continuity projection and adversarial privacy tests.
//!
//! Verifies all 8 movement categories, duplicate identical permanents across
//! handle rotation, 1:many Mutate/Meld splits, many:1 merges, simultaneous
//! board wipes, combat declarations & damage, replay seek vs forward continuity,
//! and zero hidden-info leakage across shuffles, opponent draws, opponent
//! hand -> face-down exile, and replay/spectator visibility toggles.
use super::*;
use crate::{
    amount::Amount,
    native_game::movements::{
        MovementContinuityTracker, MovementTransitionStep, RetainedMovementStep,
        ViewerHandleSnapshot, project_movement_batch, reset_movement_batch,
    },
    player_wire::{
        PlayerCharacteristics, PlayerMovementCategory, PlayerMovementContinuityMode,
        PlayerMovementPositionHint, PlayerMovementReason, PlayerMovementVisibility,
        PlayerMovementZone, PlayerSnapshot,
    },
};
use spellwake_contracts::{
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    characteristics::{KeywordAbility, ObjectCharacteristics},
    combat::{AttackDeclaration, BlockDeclaration, CombatDecision, CombatRules},
    effects::{Program, SeedCard},
    game::{DecisionReply, GameCommand, GameContext, GameId, GameInput, RuleFrame},
    land::LandType,
    mana::{
        ManaAbility, ManaAbilityId, ManaAbilityRef, ManaCost, ManaOutput, ManaPayment, ManaSpend,
        ManaType,
    },
    object_identity::{CardId, ControllerChange, GameObject, ObjectDestination},
    occurrence::{
        EventCause, EventOccurrence, ExecutionBindings, OccurrenceId, RulesEvent, RulesJournal,
        RulesOccurrence, RulesRecord, WaitingInstance, ZoneOccurrence, ZoneReason,
    },
    priority::SeatId,
    program::{
        AffectedPlayers, BodyTarget, ExecutableBody, ExileAction, Instruction, ObjectFilter,
        ValueExpr,
    },
    setup::GameSeed,
    shuffle::{EntropyTape, ShuffleRecord},
    stack_window::StackEntry,
    targets::TargetRef,
    token::TokenEntryPreview,
    toolbox::{
        DrawCardsSpec, GraveyardSemantics, ObjectQuery, PlayerSelector, QuerySlice, QueryZone,
        ZoneDest, ZoneOpSpec,
    },
    turn::{Step, TurnStart},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const SEAT_A: SeatId = SeatId(17);
const SEAT_B: SeatId = SeatId(4);

fn uuid_a() -> Uuid {
    Uuid::from_u128(101)
}
fn uuid_b() -> Uuid {
    Uuid::from_u128(102)
}
fn ctx_id() -> Uuid {
    Uuid::from_u128(103)
}
fn roster() -> Vec<NativeSeatBinding> {
    vec![
        NativeSeatBinding {
            seat_id: uuid_a(),
            native_seat: SEAT_A,
        },
        NativeSeatBinding {
            seat_id: uuid_b(),
            native_seat: SEAT_B,
        },
    ]
}

fn vocab() -> Arc<CreatureTypeVocabulary> {
    Arc::new(
        CreatureTypeVocabulary::new(
            "movement-test".into(),
            [9u8; 32],
            vec!["Bear".into(), "Beast".into(), "Bird".into()],
        )
        .unwrap(),
    )
}

fn ctx(v: &CreatureTypeVocabulary) -> GameContext {
    GameContext::new(
        "movement-test-release".into(),
        v.rules_revision().to_owned(),
        "movement-test-cat".into(),
        "movement-test-prog".into(),
        "movement-test-prof".into(),
        v.id(),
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
        definition: &Program,
    ) -> Result<NativeObjectDisplay, NativeProjectionError> {
        let name = definition
            .names
            .iter()
            .next()
            .map(|n| n.as_str().to_owned())
            .unwrap_or_else(|| "Card".to_owned());
        Ok(NativeObjectDisplay {
            definition_id: None,
            printing_id: None,
            custom_card_revision_id: None,
            characteristics: PlayerCharacteristics {
                name,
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
        Ok("Spell".into())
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

fn single_name(name: &str) -> ObjectNames {
    ObjectNames::single(EnglishCardName::new(name.to_owned()).unwrap())
}

fn named_island() -> Program {
    let mut p = Program::land(
        BTreeSet::from([LandType::Island]),
        vec![ManaAbility {
            id: ManaAbilityId(0),
            output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Blue, 1.into())])),
        }],
    );
    p.names = single_name("Island");
    p
}

fn named_wind_drake() -> Program {
    let mut p = Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new());
    p.names = single_name("Wind Drake");
    p
}

fn named_haste_bear(name: &str) -> Program {
    let mut p = Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new())
        .with_printed_keywords([KeywordAbility::Haste]);
    p.names = single_name(name);
    p
}

fn named_destroy_instant() -> Program {
    let mut p = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::Targets,
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Destroy {
                        allow_regenerate: true,
                    },
                },
            )))],
        ),
    );
    p.names = single_name("Murder");
    p
}

fn named_board_wipe() -> Program {
    let mut p = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Battlefield,
                    filter: Box::new(ObjectFilter::default()),
                    slice: QuerySlice::All,
                },
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Destroy {
                        allow_regenerate: true,
                    },
                },
            )))],
        ),
    );
    p.names = single_name("Wrath of God");
    p
}

fn make_state_at(
    cards: Vec<SeedCard>,
    active: SeatId,
    step: Step,
    v: Arc<CreatureTypeVocabulary>,
    game_num: u128,
) -> GameState {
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
        vec![],
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&v),
        Arc::new(NameRules::literal_names()),
    );
    GameState::initialize_scheduled(
        GameId(game_num),
        ctx(&v),
        seed,
        TurnStart { number: 1, step },
    )
    .unwrap()
    .into_state()
    .with_entropy(EntropyTape::new(vec![11, 23, 37, 41, 53, 67, 79, 83]))
}

fn make_state(cards: Vec<SeedCard>, v: Arc<CreatureTypeVocabulary>) -> GameState {
    make_state_at(cards, SEAT_A, Step::PrecombatMain, v, 777)
}

fn project_with_handles(
    state: &GameState,
    viewer: Uuid,
    seq: u64,
    v: &CreatureTypeVocabulary,
    disclosure: NativeDisclosure,
) -> (PlayerSnapshot, ViewerHandleSnapshot) {
    let binding = NativeBinding::new(ctx_id(), state.basis().clone(), roster(), viewer).unwrap();
    let mut scope = NativeScope::new(state, binding).unwrap();
    let display = TestDisplay(ctx(v));
    let meta = NativeProjectionMetadata {
        through_event_sequence: Amount::from(seq),
        deadline_at: None,
        disclosure,
    };
    let projected = scope.project_with_facts(&meta, &display).unwrap();
    let snap = projected.snapshot().clone();
    let handles = ViewerHandleSnapshot::from_scope(&scope, &snap, disclosure, None);
    (snap, handles)
}

fn assert_movement_batch_valid(snap: &PlayerSnapshot) {
    let objects: BTreeSet<_> = snap
        .visible_objects
        .iter()
        .map(|o| o.handle.clone())
        .collect();
    let stack: BTreeSet<_> = snap.stack.iter().map(|s| s.handle.clone()).collect();
    let seats = [uuid_a(), uuid_b()];
    let batch = snap
        .movements
        .as_ref()
        .expect("movement batch expected on snapshot");
    batch
        .validate(&snap.through_event_sequence, &objects, &stack, &seats)
        .expect("movement batch must pass strict wire validation");
    // Round-trip JSON serde validation
    let json = serde_json::to_string(batch).expect("serialize movement batch");
    let decoded: crate::player_wire::PlayerMovementBatch =
        serde_json::from_str(&json).expect("deserialize movement batch");
    assert!(decoded == *batch);
}

#[test]
fn wind_drake_cast_resolve_destroy_tracks_owner_continuity_and_protects_opponent_hand() {
    let v = vocab();
    let s0 = make_state(
        vec![
            SeedCard {
                card: CardId(1),
                owner: SEAT_A,
                destination: ObjectDestination::Hand,
                program: named_wind_drake(),
            },
            SeedCard {
                card: CardId(2),
                owner: SEAT_A,
                destination: ObjectDestination::Hand,
                program: named_destroy_instant(),
            },
        ],
        Arc::clone(&v),
    );
    let (_snap0_a, h0_a) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let (_snap0_b, h0_b) =
        project_with_handles(&s0, uuid_b(), 0, &v, NativeDisclosure::LiveParticipant);
    let drake_obj0 = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let drake_h0 = h0_a.objects.get(&drake_obj0).unwrap().clone();
    // Opponent MUST NOT have any handle for seat A's hand card.
    assert!(!h0_b.objects.contains_key(&drake_obj0));

    // Step 1: Seat A casts Wind Drake from hand -> stack.
    let cand1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastUntargeted {
                spell: drake_obj0,
                payment: None,
            },
        })
        .unwrap();
    let s1 = cand1.state().clone();
    let (mut snap1_a, h1_a) =
        project_with_handles(&s1, uuid_a(), 1, &v, NativeDisclosure::LiveParticipant);
    let (mut snap1_b, h1_b) =
        project_with_handles(&s1, uuid_b(), 1, &v, NativeDisclosure::LiveParticipant);

    let batch1_a = project_movement_batch(
        &roster(),
        Some(&h0_a),
        &h1_a,
        &[MovementTransitionStep {
            event_sequence: Amount::from(1),
            before: &s0,
            journal: cand1.rules_journal(),
            after: &s1,
        }],
        PlayerMovementContinuityMode::SnapshotReset,
    );
    let batch1_b = project_movement_batch(
        &roster(),
        Some(&h0_b),
        &h1_b,
        &[MovementTransitionStep {
            event_sequence: Amount::from(1),
            before: &s0,
            journal: cand1.rules_journal(),
            after: &s1,
        }],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    let drake_obj1 = s1
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let drake_h1_a = h1_a.objects.get(&drake_obj1).unwrap().clone();
    let drake_h1_b = h1_b.objects.get(&drake_obj1).unwrap().clone();
    assert!(drake_h0 != drake_h1_a);

    // Owner sees continuous Hand (H0) -> Stack (H1) with breaksContinuity == false.
    let cast_a = batch1_a
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::CastAnnounce)
        .expect("cast-announce event for owner");
    assert_eq!(cast_a.category, PlayerMovementCategory::Stack);
    assert!(!cast_a.breaks_continuity);
    assert!(cast_a.sources[0].handle.as_ref() == Some(&drake_h0));
    assert!(cast_a.destinations[0].handle.as_ref() == Some(&drake_h1_a));
    assert!(cast_a.destinations[0].stack_handle.is_some());

    // Opponent sees ANONYMOUS Hand (zero handles!) -> Known Stack (H1_b) with breaksContinuity == true.
    let cast_b = batch1_b
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::CastAnnounce)
        .expect("cast-announce event for opponent");
    assert!(cast_b.breaks_continuity);
    assert_eq!(
        cast_b.sources[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert!(cast_b.sources[0].handle.is_none());
    assert!(cast_b.sources[0].stack_handle.is_none());
    assert!(cast_b.destinations[0].handle.as_ref() == Some(&drake_h1_b));

    snap1_a.movements = Some(batch1_a);
    snap1_b.movements = Some(batch1_b);
    assert_movement_batch_valid(&snap1_a);
    assert_movement_batch_valid(&snap1_b);

    // Step 2 & 3: Both players pass -> Wind Drake resolves onto Battlefield!
    let cand2 = s1
        .advance(GameInput {
            basis: s1.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s2 = cand2.state().clone();
    let cand3 = s2
        .advance(GameInput {
            basis: s2.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s3 = cand3.state().clone();
    let (mut snap3_b, h3_b) =
        project_with_handles(&s3, uuid_b(), 3, &v, NativeDisclosure::LiveParticipant);

    let batch3_b = project_movement_batch(
        &roster(),
        Some(&h1_b),
        &h3_b,
        &[
            MovementTransitionStep {
                event_sequence: Amount::from(2),
                before: &s1,
                journal: cand2.rules_journal(),
                after: &s2,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(3),
                before: &s2,
                journal: cand3.rules_journal(),
                after: &s3,
            },
        ],
        PlayerMovementContinuityMode::SnapshotReset,
    );
    let drake_obj3 = s3
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let drake_h3_b = h3_b.objects.get(&drake_obj3).unwrap().clone();
    let resolve_ev = batch3_b
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::ResolvePermanent)
        .expect("resolve-permanent event");
    assert!(!resolve_ev.breaks_continuity);
    assert!(resolve_ev.sources[0].handle.as_ref() == Some(&drake_h1_b));
    assert!(resolve_ev.destinations[0].handle.as_ref() == Some(&drake_h3_b));
    assert_eq!(
        resolve_ev.destinations[0].zone,
        PlayerMovementZone::Battlefield
    );

    snap3_b.movements = Some(batch3_b);
    assert_movement_batch_valid(&snap3_b);

    // Step 4-6: Seat A casts Murder targeting Wind Drake -> Destroyed to graveyard!
    let murder_obj3 = s3
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .unwrap();
    let cand4 = s3
        .advance(GameInput {
            basis: s3.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Cast {
                spell: murder_obj3,
                target: TargetRef::Object(drake_obj3),
            },
        })
        .unwrap();
    let s4 = cand4.state().clone();
    let cand5 = s4
        .advance(GameInput {
            basis: s4.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s5 = cand5.state().clone();
    let cand6 = s5
        .advance(GameInput {
            basis: s5.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s6 = cand6.state().clone();
    let (mut snap6_b, h6_b) =
        project_with_handles(&s6, uuid_b(), 6, &v, NativeDisclosure::LiveParticipant);
    let batch6_b = project_movement_batch(
        &roster(),
        Some(&h3_b),
        &h6_b,
        &[
            MovementTransitionStep {
                event_sequence: Amount::from(4),
                before: &s3,
                journal: cand4.rules_journal(),
                after: &s4,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(5),
                before: &s4,
                journal: cand5.rules_journal(),
                after: &s5,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(6),
                before: &s5,
                journal: cand6.rules_journal(),
                after: &s6,
            },
        ],
        PlayerMovementContinuityMode::SnapshotReset,
    );
    let drake_obj6 = s6
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let drake_h6_b = h6_b.objects.get(&drake_obj6).unwrap().clone();
    let destroy_ev = batch6_b
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::Destroy)
        .expect("destroy event");
    assert!(!destroy_ev.breaks_continuity);
    assert!(destroy_ev.sources[0].handle.as_ref() == Some(&drake_h3_b));
    assert!(destroy_ev.destinations[0].handle.as_ref() == Some(&drake_h6_b));
    assert_eq!(
        destroy_ev.destinations[0].zone,
        PlayerMovementZone::Graveyard
    );

    snap6_b.movements = Some(batch6_b);
    assert_movement_batch_valid(&snap6_b);
}

#[test]
fn duplicate_identical_islands_preserve_exact_continuity_across_handle_rotation() {
    let v = vocab();
    let s0 = make_state(
        vec![
            SeedCard {
                card: CardId(10),
                owner: SEAT_A,
                destination: ObjectDestination::Battlefield { controller: SEAT_A },
                program: named_island(),
            },
            SeedCard {
                card: CardId(11),
                owner: SEAT_A,
                destination: ObjectDestination::Battlefield { controller: SEAT_A },
                program: named_island(),
            },
        ],
        Arc::clone(&v),
    );
    let (_snap0, h0) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let isl1_id = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(10))
        .unwrap();
    let isl2_id = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(11))
        .unwrap();
    let isl1_h0 = h0.objects.get(&isl1_id).unwrap().clone();
    let isl2_h0 = h0.objects.get(&isl2_id).unwrap().clone();

    let cand1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::ActivateMana {
                source: isl1_id,
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            },
        })
        .unwrap();
    let s1 = cand1.state().clone();
    let (mut snap1, h1) =
        project_with_handles(&s1, uuid_a(), 1, &v, NativeDisclosure::LiveParticipant);
    let isl1_h1 = h1.objects.get(&isl1_id).unwrap().clone();
    let isl2_h1 = h1.objects.get(&isl2_id).unwrap().clone();
    assert!(isl1_h0 != isl1_h1);
    assert!(isl2_h0 != isl2_h1);

    let batch = project_movement_batch(
        &roster(),
        Some(&h0),
        &h1,
        &[MovementTransitionStep {
            event_sequence: Amount::from(1),
            before: &s0,
            journal: cand1.rules_journal(),
            after: &s1,
        }],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    let tap = batch
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::Tap)
        .expect("tap event for Island #1");
    assert_eq!(tap.category, PlayerMovementCategory::BattlefieldState);
    assert!(!tap.breaks_continuity);
    assert!(tap.sources[0].handle.as_ref() == Some(&isl1_h0));
    assert!(tap.destinations[0].handle.as_ref() == Some(&isl1_h1));

    assert!(
        batch
            .handle_continuity
            .iter()
            .any(|link| link.previous_handle == isl2_h0 && link.current_handle == isl2_h1),
        "identical stationary Island #2 must carry exact handle_continuity"
    );
    assert!(
        !batch
            .handle_continuity
            .iter()
            .any(|link| link.previous_handle == isl1_h0 && link.current_handle == isl2_h1)
    );

    snap1.movements = Some(batch);
    assert_movement_batch_valid(&snap1);
}

#[test]
fn simultaneous_board_wipe_and_one_to_many_mutate_split_project_deterministically() {
    let v = vocab();
    let s0 = make_state(
        vec![
            SeedCard {
                card: CardId(1),
                owner: SEAT_A,
                destination: ObjectDestination::Hand,
                program: named_board_wipe(),
            },
            SeedCard {
                card: CardId(2),
                owner: SEAT_A,
                destination: ObjectDestination::Battlefield { controller: SEAT_A },
                program: named_wind_drake(),
            },
            SeedCard {
                card: CardId(3),
                owner: SEAT_A,
                destination: ObjectDestination::Battlefield { controller: SEAT_A },
                program: named_wind_drake(),
            },
            SeedCard {
                card: CardId(4),
                owner: SEAT_B,
                destination: ObjectDestination::Battlefield { controller: SEAT_B },
                program: named_wind_drake(),
            },
        ],
        Arc::clone(&v),
    );
    let (_snap0, h0) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let wipe_obj = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();

    let c1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastUntargeted {
                spell: wipe_obj,
                payment: None,
            },
        })
        .unwrap();
    let s1 = c1.state().clone();
    let c2 = s1
        .advance(GameInput {
            basis: s1.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s2 = c2.state().clone();
    let c3 = s2
        .advance(GameInput {
            basis: s2.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s3 = c3.state().clone();

    let (mut snap3, h3) =
        project_with_handles(&s3, uuid_a(), 3, &v, NativeDisclosure::LiveParticipant);
    let batch = project_movement_batch(
        &roster(),
        Some(&h0),
        &h3,
        &[
            MovementTransitionStep {
                event_sequence: Amount::from(1),
                before: &s0,
                journal: c1.rules_journal(),
                after: &s1,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(2),
                before: &s1,
                journal: c2.rules_journal(),
                after: &s2,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(3),
                before: &s2,
                journal: c3.rules_journal(),
                after: &s3,
            },
        ],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    // All 3 destroyed creatures share one simultaneous batchId and preserve continuity!
    let destroys: Vec<_> = batch
        .events
        .iter()
        .filter(|e| e.reason == PlayerMovementReason::Destroy)
        .collect();
    assert_eq!(destroys.len(), 3);
    assert_eq!(destroys[0].batch_id, destroys[1].batch_id);
    assert_eq!(destroys[1].batch_id, destroys[2].batch_id);
    assert!(destroys.iter().all(|e| !e.breaks_continuity));
    assert!(
        destroys
            .iter()
            .all(|e| e.sources[0].handle.is_some() && e.destinations[0].handle.is_some())
    );

    snap3.movements = Some(batch);
    assert_movement_batch_valid(&snap3);

    // Also test 1:many Mutate/Meld split (`additional_arrivals`), Transform, TurnFaceUp,
    // TokenCreated, Attach/Detach, ControlChange, Merge, and Shuffle using real captured
    // SupportedAppearances from the wipe event above!
    let mut captured_event_id = None;
    let mut captured_zone_changes: Vec<ZoneOccurrence> = Vec::new();
    for rec in &c3.rules_journal().records {
        if let RulesRecord::Event(ev) = rec {
            for occ in &ev.occurrences {
                if let RulesOccurrence::ZoneChange(z) = &occ.value
                    && z.reason == ZoneReason::Destroyed
                {
                    captured_event_id = Some(ev.id);
                    captured_zone_changes.push((**z).clone());
                }
            }
        }
    }
    let ev_id = captured_event_id.expect("board wipe produced ZoneChange event id");
    assert!(captured_zone_changes.len() >= 2);
    let z0 = &captured_zone_changes[0];
    let z1 = &captured_zone_changes[1];
    let occ = |idx: u64, value: RulesOccurrence| EventOccurrence {
        id: OccurrenceId {
            event: ev_id,
            index: idx,
        },
        value,
    };
    let synth_journal = RulesJournal {
        records: vec![RulesRecord::Event(RulesEvent {
            id: ev_id,
            cause: EventCause::MechanismUnit,
            occurrences: vec![
                // 1:many separation (Mutate/Meld split)
                occ(
                    0,
                    RulesOccurrence::ZoneChange(Box::new(ZoneOccurrence {
                        additional_arrivals: vec![z1.after.clone()],
                        madness: false,
                        before: z0.before.clone(),
                        after: z0.after.clone(),
                        reason: ZoneReason::Destroyed,
                    })),
                ),
                // Battlefield-state: Transform & TurnFaceUp
                occ(
                    1,
                    RulesOccurrence::Transformed {
                        before: Box::new(z0.before.clone()),
                        after: Box::new(z0.before.clone()),
                    },
                ),
                occ(
                    2,
                    RulesOccurrence::TurnedFaceUpByEffect {
                        before: Box::new(z1.before.clone()),
                        after: Box::new(z1.before.clone()),
                    },
                ),
                // Creation: TokenCreated (0 sources -> 1 destination)
                occ(
                    3,
                    RulesOccurrence::TokenCreated {
                        creator: SEAT_A,
                        after: Box::new(z0.after.clone()),
                    },
                ),
                // Relationship: Attach, Detach, ControlChange, Merge
                occ(
                    4,
                    RulesOccurrence::AttachmentChanged {
                        source: z0.before.object.id(),
                        before: None,
                        after: Some(TargetRef::Object(z1.before.object.id())),
                    },
                ),
                occ(
                    5,
                    RulesOccurrence::AttachmentChanged {
                        source: z0.before.object.id(),
                        before: Some(TargetRef::Object(z1.before.object.id())),
                        after: None,
                    },
                ),
                occ(
                    6,
                    RulesOccurrence::ControllerChanged(ControllerChange {
                        before: z1.before.object.clone(),
                        after: z1.before.object.clone(),
                    }),
                ),
                occ(
                    7,
                    RulesOccurrence::Mutated {
                        permanent: z1.before.object.id(),
                    },
                ),
                // Hidden: Shuffle
                occ(
                    8,
                    RulesOccurrence::Shuffled(ShuffleRecord {
                        player: SEAT_B,
                        algorithm: "fisher-yates",
                        before: vec![z0.before.object.id()],
                        after: vec![z0.before.object.id()],
                        entropy_start: 0,
                        entropy_end: 1,
                    }),
                ),
            ],
        })],
    };

    let (_snap_s3, h_s3_after) =
        project_with_handles(&s3, uuid_a(), 1, &v, NativeDisclosure::LiveParticipant);
    let synth_batch = project_movement_batch(
        &roster(),
        Some(&h0),
        &h_s3_after,
        &[MovementTransitionStep {
            event_sequence: Amount::from(1),
            before: &s0,
            journal: &synth_journal,
            after: &s3,
        }],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    let split = synth_batch
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::Separate)
        .expect("1:many Mutate/Meld separation");
    assert_eq!(split.category, PlayerMovementCategory::Relationship);
    assert_eq!(split.sources.len(), 1);
    assert_eq!(split.destinations.len(), 2);
    assert!(!split.breaks_continuity);

    let reasons: Vec<_> = synth_batch.events.iter().map(|e| e.reason).collect();
    for expected in [
        PlayerMovementReason::Transform,
        PlayerMovementReason::TurnFaceUp,
        PlayerMovementReason::TokenCreated,
        PlayerMovementReason::Attach,
        PlayerMovementReason::Detach,
        PlayerMovementReason::ControlChange,
        PlayerMovementReason::Merge,
        PlayerMovementReason::Shuffle,
    ] {
        assert!(reasons.contains(&expected), "missing reason {expected:?}");
    }
    let tok = synth_batch
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::TokenCreated)
        .unwrap();
    assert!(tok.sources.is_empty());
    assert_eq!(tok.destinations.len(), 1);

    let shuf = synth_batch
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::Shuffle)
        .unwrap();
    assert!(shuf.breaks_continuity);
    assert!(shuf.sources[0].handle.is_none());
    assert!(shuf.destinations[0].handle.is_none());
    assert_eq!(
        shuf.sources[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert_eq!(
        shuf.destinations[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
}

#[test]
fn real_combat_declarations_and_combat_damage_project_cleanly() {
    let v = vocab();
    let s0 = make_state_at(
        vec![
            SeedCard {
                card: CardId(1),
                owner: SEAT_A,
                destination: ObjectDestination::Battlefield { controller: SEAT_A },
                program: named_haste_bear("Attacker Bear"),
            },
            SeedCard {
                card: CardId(2),
                owner: SEAT_B,
                destination: ObjectDestination::Battlefield { controller: SEAT_B },
                program: named_haste_bear("Blocker Bear"),
            },
        ],
        SEAT_A,
        Step::BeginningCombat,
        Arc::clone(&v),
        780,
    );
    let atk_id = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let blk_id = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(2))
        .unwrap();

    // Pass priority through BeginningCombat into DeclareAttackers decision.
    let c1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s1 = c1.state().clone();
    let c2 = s1
        .advance(GameInput {
            basis: s1.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s2 = c2.state().clone();
    assert!(matches!(
        s2.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
    ));

    let (_snap2, h2) =
        project_with_handles(&s2, uuid_a(), 2, &v, NativeDisclosure::LiveParticipant);
    let atk_h2 = h2.objects.get(&atk_id).unwrap().clone();
    let blk_h2 = h2.objects.get(&blk_id).unwrap().clone();

    // Declare attacker!
    let c3 = s2
        .advance(GameInput {
            basis: s2.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Reply {
                decision: s2.pending_decision().unwrap().id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_id,
                    defender: SEAT_B,
                    defending_planeswalker: None,
                }]),
            },
        })
        .unwrap();
    let s3 = c3.state().clone();
    // Pass DeclareAttackers priority -> DeclareBlockers decision.
    let c4 = s3
        .advance(GameInput {
            basis: s3.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s4 = c4.state().clone();
    let c5 = s4
        .advance(GameInput {
            basis: s4.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s5 = c5.state().clone();
    assert!(matches!(
        s5.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
    ));

    // Declare blocker!
    let c6 = s5
        .advance(GameInput {
            basis: s5.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Reply {
                decision: s5.pending_decision().unwrap().id(),
                choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: blk_id,
                    attacker: atk_id,
                }]),
            },
        })
        .unwrap();
    let s6 = c6.state().clone();

    // Pass DeclareBlockers priority -> CombatDamage dealt (2/2 trades with 2/2)!
    let c7 = s6
        .advance(GameInput {
            basis: s6.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s7 = c7.state().clone();
    let c8 = s7
        .advance(GameInput {
            basis: s7.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s8 = c8.state().clone();

    let (mut snap8, h8) =
        project_with_handles(&s8, uuid_a(), 8, &v, NativeDisclosure::LiveParticipant);
    let batch = project_movement_batch(
        &roster(),
        Some(&h2),
        &h8,
        &[
            MovementTransitionStep {
                event_sequence: Amount::from(3),
                before: &s2,
                journal: c3.rules_journal(),
                after: &s3,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(4),
                before: &s3,
                journal: c4.rules_journal(),
                after: &s4,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(5),
                before: &s4,
                journal: c5.rules_journal(),
                after: &s5,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(6),
                before: &s5,
                journal: c6.rules_journal(),
                after: &s6,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(7),
                before: &s6,
                journal: c7.rules_journal(),
                after: &s7,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(8),
                before: &s7,
                journal: c8.rules_journal(),
                after: &s8,
            },
        ],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    assert!(batch.events.iter().any(|e| {
        e.category == PlayerMovementCategory::Combat
            && e.reason == PlayerMovementReason::DeclareAttacker
            && e.sources[0].handle.as_ref() == Some(&atk_h2)
    }));
    assert!(batch.events.iter().any(|e| {
        e.category == PlayerMovementCategory::Combat
            && e.reason == PlayerMovementReason::DeclareBlocker
            && e.sources[0].handle.as_ref() == Some(&blk_h2)
    }));
    assert!(batch.events.iter().any(|e| {
        e.category == PlayerMovementCategory::Combat
            && e.reason == PlayerMovementReason::CombatDamage
    }));

    snap8.movements = Some(batch);
    assert_movement_batch_valid(&snap8);
}

#[test]
fn adversarial_privacy_opponent_draw_and_shuffle_leak_zero_handles() {
    let v = vocab();
    let mut draw_and_shuffle = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::ZoneOp(Box::new(ZoneOpSpec::shuffle(PlayerSelector::Fixed(SEAT_B)))),
                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Group(AffectedPlayers::EachOpponent),
                    ValueExpr::literal(3),
                ))),
            ],
        ),
    );
    draw_and_shuffle.names = single_name("Shuffle And Opponent Draw Three");

    let s0 = make_state(
        vec![
            SeedCard {
                card: CardId(1),
                owner: SEAT_A,
                destination: ObjectDestination::Hand,
                program: draw_and_shuffle,
            },
            SeedCard {
                card: CardId(2),
                owner: SEAT_B,
                destination: ObjectDestination::LibraryTop,
                program: named_wind_drake(),
            },
            SeedCard {
                card: CardId(3),
                owner: SEAT_B,
                destination: ObjectDestination::LibraryTop,
                program: named_island(),
            },
            SeedCard {
                card: CardId(4),
                owner: SEAT_B,
                destination: ObjectDestination::LibraryTop,
                program: named_island(),
            },
        ],
        Arc::clone(&v),
    );
    let (_snap0_a, h0_a) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let spell_obj = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();

    let c1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastUntargeted {
                spell: spell_obj,
                payment: None,
            },
        })
        .unwrap();
    let s1 = c1.state().clone();
    let c2 = s1
        .advance(GameInput {
            basis: s1.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s2 = c2.state().clone();
    let c3 = s2
        .advance(GameInput {
            basis: s2.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap();
    let s3 = c3.state().clone();

    let (mut snap3_a, h3_a) =
        project_with_handles(&s3, uuid_a(), 3, &v, NativeDisclosure::LiveParticipant);
    let batch3_a = project_movement_batch(
        &roster(),
        Some(&h0_a),
        &h3_a,
        &[
            MovementTransitionStep {
                event_sequence: Amount::from(1),
                before: &s0,
                journal: c1.rules_journal(),
                after: &s1,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(2),
                before: &s1,
                journal: c2.rules_journal(),
                after: &s2,
            },
            MovementTransitionStep {
                event_sequence: Amount::from(3),
                before: &s2,
                journal: c3.rules_journal(),
                after: &s3,
            },
        ],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    // Shuffle MUST be anonymous with zero handles and breaksContinuity == true.
    let shuf = batch3_a
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::Shuffle)
        .expect("shuffle event");
    assert!(shuf.breaks_continuity);
    assert_eq!(
        shuf.sources[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert_eq!(
        shuf.destinations[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert!(shuf.sources[0].handle.is_none());
    assert!(shuf.destinations[0].handle.is_none());

    // Opponent's 3 draws MUST coalesce into anonymous batch motion with ZERO handles!
    let draw_events: Vec<_> = batch3_a
        .events
        .iter()
        .filter(|e| e.reason == PlayerMovementReason::Draw)
        .collect();
    assert_eq!(draw_events.len(), 1, "consecutive anonymous draws coalesce");
    let draw_ev = draw_events[0];
    assert!(draw_ev.breaks_continuity);
    assert_eq!(
        draw_ev.sources[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert_eq!(
        draw_ev.destinations[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert!(draw_ev.sources[0].handle.is_none());
    assert!(draw_ev.sources[0].stack_handle.is_none());
    assert!(draw_ev.destinations[0].handle.is_none());
    assert!(draw_ev.destinations[0].stack_handle.is_none());
    assert_eq!(draw_ev.sources[0].count, Some(3));
    assert_eq!(draw_ev.destinations[0].count, Some(3));
    assert_eq!(
        draw_ev.sources[0].position_hint,
        Some(PlayerMovementPositionHint::Top)
    );
    assert_eq!(draw_ev.sources[0].owner_seat_id, uuid_b());
    assert_eq!(draw_ev.destinations[0].owner_seat_id, uuid_b());

    snap3_a.movements = Some(batch3_a);
    assert_movement_batch_valid(&snap3_a);
}

#[test]
fn adversarial_privacy_opponent_hand_to_face_down_exile_never_emits_handles() {
    let v = vocab();
    let mut foretell_card = named_wind_drake();
    foretell_card.exile_action = Some(ExileAction::Foretell {
        price: ManaCost::free(),
        x_symbols: 0,
    });
    let sb0 = make_state_at(
        vec![
            SeedCard {
                card: CardId(20),
                owner: SEAT_B,
                destination: ObjectDestination::Hand,
                program: foretell_card,
            },
            SeedCard {
                card: CardId(21),
                owner: SEAT_B,
                destination: ObjectDestination::Battlefield { controller: SEAT_B },
                program: named_island(),
            },
            SeedCard {
                card: CardId(22),
                owner: SEAT_B,
                destination: ObjectDestination::Battlefield { controller: SEAT_B },
                program: named_island(),
            },
        ],
        SEAT_B,
        Step::PrecombatMain,
        Arc::clone(&v),
        778,
    );

    let i1 = sb0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(21))
        .unwrap();
    let i2 = sb0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(22))
        .unwrap();
    let sb1 = sb0
        .advance(GameInput {
            basis: sb0.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::ActivateMana {
                source: i1,
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            },
        })
        .unwrap()
        .into_state();
    let sb2 = sb1
        .advance(GameInput {
            basis: sb1.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::ActivateMana {
                source: i2,
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            },
        })
        .unwrap()
        .into_state();

    let (_snap2_a, h2_a) =
        project_with_handles(&sb2, uuid_a(), 2, &v, NativeDisclosure::LiveParticipant);
    let (_snap2_b, h2_b) =
        project_with_handles(&sb2, uuid_b(), 2, &v, NativeDisclosure::LiveParticipant);

    let foretell_obj = sb2
        .execution()
        .window()
        .cards()
        .current_identity(CardId(20))
        .unwrap();
    let cand3 = sb2
        .advance(GameInput {
            basis: sb2.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Foretell {
                source: foretell_obj,
                payment: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Blue,
                        amount: 2.into(),
                    }],
                    ..Default::default()
                }),
            },
        })
        .unwrap();
    let sb3 = cand3.state().clone();
    let (mut snap3_a, h3_a) =
        project_with_handles(&sb3, uuid_a(), 3, &v, NativeDisclosure::LiveParticipant);
    let (mut snap3_b, h3_b) =
        project_with_handles(&sb3, uuid_b(), 3, &v, NativeDisclosure::LiveParticipant);

    let batch_a = project_movement_batch(
        &roster(),
        Some(&h2_a),
        &h3_a,
        &[MovementTransitionStep {
            event_sequence: Amount::from(3),
            before: &sb2,
            journal: cand3.rules_journal(),
            after: &sb3,
        }],
        PlayerMovementContinuityMode::SnapshotReset,
    );
    let batch_b = project_movement_batch(
        &roster(),
        Some(&h2_b),
        &h3_b,
        &[MovementTransitionStep {
            event_sequence: Amount::from(3),
            before: &sb2,
            journal: cand3.rules_journal(),
            after: &sb3,
        }],
        PlayerMovementContinuityMode::SnapshotReset,
    );

    // Viewer A (opponent): BOTH source (opponent hand) AND destination (face-down exile)
    // MUST be strictly Anonymous with ZERO handles and breaksContinuity == true!
    let exile_a = batch_a
        .events
        .iter()
        .find(|e| {
            e.destinations
                .iter()
                .any(|d| d.zone == PlayerMovementZone::Exile)
        })
        .expect("opponent hand -> exile face-down movement event");
    assert!(exile_a.breaks_continuity);
    assert_eq!(exile_a.sources[0].zone, PlayerMovementZone::Hand);
    assert_eq!(
        exile_a.sources[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert!(exile_a.sources[0].handle.is_none());
    assert_eq!(exile_a.destinations[0].zone, PlayerMovementZone::Exile);
    assert_eq!(
        exile_a.destinations[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert!(exile_a.destinations[0].handle.is_none());
    assert!(exile_a.destinations[0].stack_handle.is_none());

    // Viewer B (owner): Known Hand -> Known Exile with continuous handles!
    let exile_b = batch_b
        .events
        .iter()
        .find(|e| {
            e.destinations
                .iter()
                .any(|d| d.zone == PlayerMovementZone::Exile)
        })
        .expect("owner hand -> exile face-down movement event");
    assert!(!exile_b.breaks_continuity);
    assert_eq!(
        exile_b.sources[0].visibility,
        PlayerMovementVisibility::Known
    );
    assert!(exile_b.sources[0].handle.is_some());
    assert_eq!(
        exile_b.destinations[0].visibility,
        PlayerMovementVisibility::Known
    );
    assert!(exile_b.destinations[0].handle.is_some());

    snap3_a.movements = Some(batch_a);
    snap3_b.movements = Some(batch_b);
    assert_movement_batch_valid(&snap3_a);
    assert_movement_batch_valid(&snap3_b);
}

#[test]
fn replay_seek_spectator_disclosure_change_and_tracker_gap_produce_clean_resets() {
    let v = vocab();
    let seed = GameSeed::with_uniform_life(
        vec![SEAT_A, SEAT_B],
        SEAT_A,
        vec![SeedCard {
            card: CardId(1),
            owner: SEAT_A,
            destination: ObjectDestination::Battlefield { controller: SEAT_A },
            program: named_island(),
        }],
        vec![CardId(1)],
        vec![],
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&v),
        Arc::new(NameRules::literal_names()),
    );
    let cand0 = GameState::initialize_scheduled(
        GameId(777),
        ctx(&v),
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap();
    let s0 = cand0.state().clone();
    let (_snap0, h0_live) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let (_snap1, h1_live) =
        project_with_handles(&s0, uuid_a(), 2, &v, NativeDisclosure::LiveParticipant);

    // Gap (seq 0 -> seq 2 with empty steps) falls back cleanly to snapshot-reset.
    let gapped = project_movement_batch(
        &roster(),
        Some(&h0_live),
        &h1_live,
        &[],
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        gapped.continuity_mode,
        PlayerMovementContinuityMode::SnapshotReset
    );
    assert!(gapped.events.is_empty());
    assert!(gapped.handle_continuity.is_empty());

    // Spectator visibility toggle (hands hidden -> hands revealed) MUST NOT link handles!
    let mut h0_spec_hidden = h0_live.clone();
    h0_spec_hidden.spectator = Some(false);
    let mut h1_spec_revealed = h1_live.clone();
    h1_spec_revealed.spectator = Some(true);
    h1_spec_revealed.through_event_sequence = Amount::from(1);
    assert!(!h0_spec_hidden.compatible_predecessor_of(&h1_spec_revealed));

    let spec_switch = project_movement_batch(
        &roster(),
        Some(&h0_spec_hidden),
        &h1_spec_revealed,
        &[],
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        spec_switch.continuity_mode,
        PlayerMovementContinuityMode::SnapshotReset
    );
    assert!(spec_switch.events.is_empty());
    assert!(spec_switch.handle_continuity.is_empty());

    // Replay seek explicitly emits ReplaySeek with empty events.
    let seek = reset_movement_batch(Amount::from(5), PlayerMovementContinuityMode::ReplaySeek);
    assert_eq!(
        seek.continuity_mode,
        PlayerMovementContinuityMode::ReplaySeek
    );
    assert_eq!(seek.from_event_sequence, Amount::from(5));
    assert_eq!(seek.to_event_sequence, Amount::from(5));
    assert!(seek.events.is_empty());

    // MovementContinuityTracker records steps and attaches forward batches on live delivery,
    // while resetting on reconnect (`allow_forward: false`).
    let tracker = MovementContinuityTracker::new();
    let isl_id = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let cand1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::ActivateMana {
                source: isl_id,
                ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
            },
        })
        .unwrap();
    let s1 = cand1.state().clone();
    let (_snap_a0, ha0) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let (_snap_a1, ha1) =
        project_with_handles(&s1, uuid_a(), 1, &v, NativeDisclosure::LiveParticipant);

    let initial = tracker.attach_for_delivery(
        &roster(),
        ha0,
        false,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        initial.continuity_mode,
        PlayerMovementContinuityMode::SnapshotReset
    );

    tracker.record_step(
        Uuid::from_u128(s0.basis().game.0),
        ctx_id(),
        RetainedMovementStep {
            from_event_sequence: Amount::from(0),
            event_sequence: Amount::from(1),
            before: Arc::new(cand0),
            after: Arc::new(cand1),
        },
    );

    let forward = tracker.attach_for_delivery(
        &roster(),
        ha1.clone(),
        true,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        forward.continuity_mode,
        PlayerMovementContinuityMode::Forward
    );
    assert!(
        forward
            .events
            .iter()
            .any(|e| e.reason == PlayerMovementReason::Tap && !e.breaks_continuity)
    );

    // Concurrent SSE + command-view delivery for the exact same cut `1` both
    // resolve against baseline `0` and emit the coherent `0 -> 1` tap transition (H3).
    let concurrent_cmd_view = tracker.project_for_delivery(
        &roster(),
        &ha1,
        true,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        concurrent_cmd_view.continuity_mode,
        PlayerMovementContinuityMode::Forward
    );
    assert_eq!(concurrent_cmd_view.from_event_sequence, Amount::from(0));
    assert_eq!(concurrent_cmd_view.to_event_sequence, Amount::from(1));
    assert!(
        concurrent_cmd_view
            .events
            .iter()
            .any(|e| e.reason == PlayerMovementReason::Tap && !e.breaks_continuity)
    );

    // Distinct spectators watching the same camera seat have isolated cache slots (C4).
    let spec_a_id = Uuid::from_u128(9001);
    let spec_b_id = Uuid::from_u128(9002);
    let spec_a0 = h0_spec_hidden.clone().with_principal(spec_a_id);
    let mut spec_a1 = ha1.clone();
    spec_a1.spectator = Some(false);
    let spec_a1 = spec_a1.with_principal(spec_a_id);
    let mut spec_b1 = ha1.clone();
    spec_b1.spectator = Some(false);
    let spec_b1 = spec_b1.with_principal(spec_b_id);

    let _ = tracker.attach_for_delivery(
        &roster(),
        spec_a0,
        false,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    let spec_a_fwd = tracker.attach_for_delivery(
        &roster(),
        spec_a1,
        true,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        spec_a_fwd.continuity_mode,
        PlayerMovementContinuityMode::Forward
    );
    // Spectator B has never delivered a baseline yet -> MUST reset, never receive Spectator A's handles!
    let spec_b_first = tracker.attach_for_delivery(
        &roster(),
        spec_b1,
        true,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        spec_b_first.continuity_mode,
        PlayerMovementContinuityMode::SnapshotReset
    );
    assert!(spec_b_first.events.is_empty());
    assert!(spec_b_first.handle_continuity.is_empty());

    let reconnect = tracker.attach_for_delivery(
        &roster(),
        ha1,
        false,
        PlayerMovementContinuityMode::SnapshotReset,
    );
    assert_eq!(
        reconnect.continuity_mode,
        PlayerMovementContinuityMode::SnapshotReset
    );
    assert!(reconnect.events.is_empty());
}

#[test]
fn replay_forward_single_step_projects_viewer_safe_movements_and_seeks_emit_replay_seek() {
    use crate::native_game::source_reader::select_replay_movement_batch;

    let v = vocab();
    let s0 = make_state(
        vec![
            SeedCard {
                card: CardId(50),
                owner: SEAT_A,
                destination: ObjectDestination::Hand,
                program: named_wind_drake(),
            },
            SeedCard {
                card: CardId(51),
                owner: SEAT_A,
                destination: ObjectDestination::Battlefield { controller: SEAT_A },
                program: named_island(),
            },
        ],
        Arc::clone(&v),
    );
    let drake_obj0 = s0
        .execution()
        .window()
        .cards()
        .current_identity(CardId(50))
        .unwrap();
    let cand1 = s0
        .advance(GameInput {
            basis: s0.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastUntargeted {
                spell: drake_obj0,
                payment: None,
            },
        })
        .unwrap();
    let s1 = cand1.state().clone();

    // Project under historical-seat (LiveParticipant) for both Seat A (actor/owner)
    // and Seat B (opponent whose view must conceal Seat A's hand).
    let (_snap0_a, h0_a_live) =
        project_with_handles(&s0, uuid_a(), 0, &v, NativeDisclosure::LiveParticipant);
    let (mut snap1_a_live, h1_a_live) =
        project_with_handles(&s1, uuid_a(), 1, &v, NativeDisclosure::LiveParticipant);
    let (_snap0_b, h0_b_live) =
        project_with_handles(&s0, uuid_b(), 0, &v, NativeDisclosure::LiveParticipant);
    let (mut snap1_b_live, h1_b_live) =
        project_with_handles(&s1, uuid_b(), 1, &v, NativeDisclosure::LiveParticipant);

    let step1 = [MovementTransitionStep {
        event_sequence: Amount::from(1),
        before: &s0,
        journal: cand1.rules_journal(),
        after: &s1,
    }];
    let forward_a_live = project_movement_batch(
        &roster(),
        Some(&h0_a_live),
        &h1_a_live,
        &step1,
        PlayerMovementContinuityMode::ReplaySeek,
    );
    let forward_b_live = project_movement_batch(
        &roster(),
        Some(&h0_b_live),
        &h1_b_live,
        &step1,
        PlayerMovementContinuityMode::ReplaySeek,
    );

    // 1. Clean forward single-step 0 -> 1 for opponent Seat B under LiveParticipant
    //    disclosure emits Forward while keeping Seat A's hand strictly Anonymous.
    let selected_b =
        select_replay_movement_batch(&snap1_b_live, Some(&Amount::from(0)), Some(&forward_b_live));
    assert_eq!(
        selected_b.continuity_mode,
        PlayerMovementContinuityMode::Forward
    );
    assert_eq!(selected_b.from_event_sequence, Amount::from(0));
    assert_eq!(selected_b.to_event_sequence, Amount::from(1));
    let cast_b = selected_b
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::CastAnnounce)
        .expect("forward replay cast event for opponent seat");
    assert!(cast_b.breaks_continuity);
    assert_eq!(
        cast_b.sources[0].visibility,
        PlayerMovementVisibility::Anonymous
    );
    assert!(cast_b.sources[0].handle.is_none());
    assert!(cast_b.destinations[0].handle.is_some());
    snap1_b_live.movements = Some(selected_b);
    assert_movement_batch_valid(&snap1_b_live);

    // 2. Clean forward single-step 0 -> 1 for owner Seat A preserves continuous
    //    Known Hand -> Stack continuity!
    let selected_a =
        select_replay_movement_batch(&snap1_a_live, Some(&Amount::from(0)), Some(&forward_a_live));
    assert_eq!(
        selected_a.continuity_mode,
        PlayerMovementContinuityMode::Forward
    );
    let cast_a = selected_a
        .events
        .iter()
        .find(|e| e.reason == PlayerMovementReason::CastAnnounce)
        .expect("forward replay cast event for owner seat");
    assert!(!cast_a.breaks_continuity);
    assert_eq!(
        cast_a.sources[0].visibility,
        PlayerMovementVisibility::Known
    );
    assert!(cast_a.sources[0].handle.is_some());
    snap1_a_live.movements = Some(selected_a);
    assert_movement_batch_valid(&snap1_a_live);

    // 3. Initial load (from = None), backward seek (2 -> 1), same-step seek (1 -> 1),
    //    and non-adjacent jump (5 -> 1) MUST emit ReplaySeek with empty events.
    for (label, from_seq) in [
        ("initial-load", None),
        ("backward-seek", Some(Amount::from(2))),
        ("same-step", Some(Amount::from(1))),
        ("forward-jump-mismatch", Some(Amount::from(5))),
    ] {
        let seek =
            select_replay_movement_batch(&snap1_b_live, from_seq.as_ref(), Some(&forward_b_live));
        assert_eq!(
            seek.continuity_mode,
            PlayerMovementContinuityMode::ReplaySeek,
            "{label} must emit replay-seek"
        );
        assert!(seek.events.is_empty(), "{label} must emit zero events");
        assert!(
            seek.handle_continuity.is_empty(),
            "{label} must emit zero handle continuity links"
        );
        assert_eq!(seek.from_event_sequence, Amount::from(1));
        assert_eq!(seek.to_event_sequence, Amount::from(1));
    }

    // 4. Non-adjacent forward jump N -> N+5 (e.g. cut 5 requested with from = 0)
    //    MUST emit ReplaySeek even if cut 5 has a valid 4 -> 5 forward batch.
    let (_snap5, h5_b) =
        project_with_handles(&s1, uuid_b(), 5, &v, NativeDisclosure::LiveParticipant);
    let (_snap4, h4_b) =
        project_with_handles(&s0, uuid_b(), 4, &v, NativeDisclosure::LiveParticipant);
    let forward_4_to_5 = project_movement_batch(
        &roster(),
        Some(&h4_b),
        &h5_b,
        &[MovementTransitionStep {
            event_sequence: Amount::from(5),
            before: &s0,
            journal: cand1.rules_journal(),
            after: &s1,
        }],
        PlayerMovementContinuityMode::ReplaySeek,
    );
    let jump_0_to_5 =
        select_replay_movement_batch(&_snap5, Some(&Amount::from(0)), Some(&forward_4_to_5));
    assert_eq!(
        jump_0_to_5.continuity_mode,
        PlayerMovementContinuityMode::ReplaySeek
    );
    assert!(jump_0_to_5.events.is_empty());

    // 5. Disclosure change (LiveParticipant -> CompletedParticipant) MUST emit ReplaySeek!
    let mut h1_b_full_disclosure = h1_b_live.clone();
    h1_b_full_disclosure.disclosure = NativeDisclosure::CompletedParticipant;
    let disclosure_change = project_movement_batch(
        &roster(),
        Some(&h0_b_live),
        &h1_b_full_disclosure,
        &step1,
        PlayerMovementContinuityMode::ReplaySeek,
    );
    assert_eq!(
        disclosure_change.continuity_mode,
        PlayerMovementContinuityMode::ReplaySeek
    );
    assert!(disclosure_change.events.is_empty());
    assert!(disclosure_change.handle_continuity.is_empty());
}
