//! Viewer-safe movement continuity projector (`sources[] -> destinations[]`).
//!
//! Translates authoritative engine `RulesJournal` transitions between a viewer's
//! prior projected handle map (`before`) and current projected handle map (`after`)
//! into a `PlayerMovementBatch` bound strictly to viewer-authorized opaque handles.
//!
//! ## Privacy Invariants
//! 1. Handles in `sources[]` and `destinations[]` are sourced EXCLUSIVELY from
//!    the viewer's own validated `before`/`after` handle registries (or opaque
//!    batch-local `t1.<uuid>` tokens for viewer-visible intermediate hops within
//!    a multi-step batch). Native `ObjectId` / `CardId` / `StackEntryId` values
//!    NEVER appear on the wire.
//! 2. Concealed zones (libraries, opponent hands, outside-the-game), face-down
//!    unknown non-battlefield cards (e.g. opponent hand -> exile face-down), and
//!    any library affected by a shuffle ALWAYS emit `visibility: Anonymous`,
//!    `handle: None`, `stack_handle: None`, and `breaks_continuity: true`.
//! 3. `handle_continuity` ONLY links `(previous_handle, current_handle)` for the
//!    exact same continuously-visible `ObjectId` or `StackEntryId` that did not
//!    cross a hidden or shuffled boundary.
use super::*;
use crate::{
    amount::Amount,
    player_wire::{
        PlayerBasis, PlayerHandle, PlayerHandleContinuity, PlayerMovementBatch,
        PlayerMovementCategory, PlayerMovementContinuityMode, PlayerMovementEndpoint,
        PlayerMovementEvent, PlayerMovementPositionHint, PlayerMovementReason,
        PlayerMovementVisibility, PlayerMovementZone, PlayerObjectIdentity, PlayerSnapshot,
    },
};
use spellwake_engine::{
    damage::{DamageKind, DamageRecipient, DamageSource},
    effects::LibraryActionKind,
    game::GameState,
    object_identity::{GameObject, ObjectId, ObjectZone},
    occurrence::{
        EventCause, OpeningMovePhase, RulesJournal, RulesOccurrence, RulesRecord,
        StateBasedMoveReason, ZoneOccurrence, ZoneReason,
    },
    priority::SeatId,
    program::LibraryPlacement,
    stack_window::{StackEntryId, StackKind},
};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Viewer-authorized handle and visibility table captured from one validated
/// projection. Kept strictly server-side; never serialized to clients.
#[derive(Clone)]
pub struct ViewerHandleSnapshot {
    /// Authenticated principal receiving this projection (seat id for participants;
    /// spectator account id for spectators so distinct spectators never share cache slots).
    pub viewer_principal_id: Uuid,
    pub viewer_seat_id: Uuid,
    pub basis: PlayerBasis,
    pub through_event_sequence: Amount,
    pub disclosure: NativeDisclosure,
    pub spectator: Option<bool>,
    pub objects: BTreeMap<ObjectId, PlayerHandle>,
    pub stack: BTreeMap<StackEntryId, PlayerHandle>,
    /// Objects whose card identity is legitimately known to this viewer (`Known`).
    pub known_objects: BTreeSet<ObjectId>,
    /// All objects present in `snapshot.visible_objects`.
    pub visible_objects: BTreeSet<ObjectId>,
    /// Public battlefield permanents present in `snapshot.visible_objects`
    /// (includes face-down permanents tracked publicly per CR 708.6).
    pub battlefield_objects: BTreeSet<ObjectId>,
    /// Public stack objects present in `snapshot.visible_objects`
    /// (includes face-down stack spells tracked publicly per CR 405).
    pub stack_objects: BTreeSet<ObjectId>,
    /// Zone recorded for each visible object in this snapshot.
    pub object_zones: BTreeMap<ObjectId, PlayerMovementZone>,
}

impl ViewerHandleSnapshot {
    /// Capture the viewer's authoritative handle table from an already-validated
    /// `NativeScope` and `PlayerSnapshot`. Only handles actually present in
    /// `snapshot.visible_objects` / `snapshot.stack` are retained.
    pub(crate) fn from_scope(
        scope: &NativeScope<'_>,
        snapshot: &PlayerSnapshot,
        disclosure: NativeDisclosure,
        spectator: Option<bool>,
    ) -> Self {
        let mut zone_kind_by_handle: BTreeMap<&PlayerHandle, PlayerMovementZone> = BTreeMap::new();
        for z in &snapshot.zones {
            zone_kind_by_handle.insert(z.handle(), PlayerMovementZone::from(z.zone_type()));
        }
        let mut visible_by_handle: BTreeMap<&PlayerHandle, (bool, PlayerMovementZone)> =
            BTreeMap::new();
        for obj in &snapshot.visible_objects {
            let known = matches!(obj.identity, PlayerObjectIdentity::Known { .. });
            let zone = zone_kind_by_handle
                .get(&obj.zone)
                .copied()
                .unwrap_or(PlayerMovementZone::Outside);
            visible_by_handle.insert(&obj.handle, (known, zone));
        }
        let stack_handles: BTreeSet<&PlayerHandle> =
            snapshot.stack.iter().map(|s| &s.handle).collect();

        let mut objects = BTreeMap::new();
        let mut stack = BTreeMap::new();
        let mut known_objects = BTreeSet::new();
        let mut visible_objects = BTreeSet::new();
        let mut battlefield_objects = BTreeSet::new();
        let mut stack_objects = BTreeSet::new();
        let mut object_zones = BTreeMap::new();

        for (handle, reference) in &scope.references {
            match *reference {
                NativeReference::Object(id) => {
                    if let Some(&(known, zone)) = visible_by_handle.get(handle) {
                        objects.insert(id, handle.clone());
                        visible_objects.insert(id);
                        object_zones.insert(id, zone);
                        if known {
                            known_objects.insert(id);
                        }
                        if zone == PlayerMovementZone::Battlefield {
                            battlefield_objects.insert(id);
                        }
                        if zone == PlayerMovementZone::Stack {
                            stack_objects.insert(id);
                        }
                    }
                }
                NativeReference::Stack(id) if stack_handles.contains(handle) => {
                    stack.insert(id, handle.clone());
                }
                _ => {}
            }
        }

        Self {
            viewer_principal_id: snapshot.viewer_seat_id,
            viewer_seat_id: snapshot.viewer_seat_id,
            basis: snapshot.basis.clone(),
            through_event_sequence: snapshot.through_event_sequence.clone(),
            disclosure,
            spectator,
            objects,
            stack,
            known_objects,
            visible_objects,
            battlefield_objects,
            stack_objects,
            object_zones,
        }
    }

    /// Bind an explicit principal (e.g. `spectator_account_id`) so distinct
    /// spectators sharing one camera seat never collide in handle caches.
    pub(crate) fn with_principal(mut self, principal_id: Uuid) -> Self {
        self.viewer_principal_id = principal_id;
        self
    }

    /// True if this snapshot belongs to the exact same viewer principal, seat,
    /// game/context/epoch, and disclosure mode as `next` (ignoring sequence).
    pub fn compatible_scope(&self, next: &Self) -> bool {
        self.viewer_principal_id == next.viewer_principal_id
            && self.viewer_seat_id == next.viewer_seat_id
            && self.basis.game_id == next.basis.game_id
            && self.basis.context_id == next.basis.context_id
            && self.basis.epoch == next.basis.epoch
            && self.disclosure == next.disclosure
            && self.spectator == next.spectator
    }

    /// True if this snapshot is eligible to serve as the continuous predecessor
    /// of `next` for the exact same viewer, game/context/epoch, and disclosure.
    pub fn compatible_predecessor_of(&self, next: &Self) -> bool {
        self.compatible_scope(next) && self.through_event_sequence <= next.through_event_sequence
    }

    fn is_trackable(&self, id: ObjectId) -> bool {
        self.known_objects.contains(&id)
            || self.battlefield_objects.contains(&id)
            || self.stack_objects.contains(&id)
    }
}

/// One authoritative engine transition step between two consecutive accepted cuts.
pub struct MovementTransitionStep<'a> {
    pub event_sequence: Amount,
    pub before: &'a GameState,
    pub journal: &'a RulesJournal,
    pub after: &'a GameState,
}

/// Owned transition record retained in bounded server-side session history for
/// live SSE/command movement continuity across multi-step gaps.
#[derive(Clone)]
pub(crate) struct RetainedMovementStep {
    pub from_event_sequence: Amount,
    pub event_sequence: Amount,
    pub before: Arc<spellwake_engine::game::NativeCandidate>,
    pub after: Arc<spellwake_engine::game::NativeCandidate>,
}

/// Build an authoritative non-forward reset batch (`snapshot-reset` or `replay-seek`).
pub fn reset_movement_batch(
    through_event_sequence: Amount,
    mode: PlayerMovementContinuityMode,
) -> PlayerMovementBatch {
    debug_assert!(mode != PlayerMovementContinuityMode::Forward);
    PlayerMovementBatch {
        from_event_sequence: through_event_sequence.clone(),
        to_event_sequence: through_event_sequence,
        continuity_mode: mode,
        events: Vec::new(),
        coin_flipped: false,
        die_rolled: false,
        handle_continuity: Vec::new(),
    }
}

/// Project a viewer-safe `PlayerMovementBatch` across `steps` from `before` to `after`.
///
/// If `before` is absent, incompatible (different disclosure/spectator/epoch),
/// or `steps` do not cover `(before.through_event_sequence, after.through_event_sequence]`
/// contiguously, returns a clean `snapshot-reset` (or `replay-seek`) batch with
/// zero invented transitions.
pub fn project_movement_batch(
    roster: &[NativeSeatBinding],
    before: Option<&ViewerHandleSnapshot>,
    after: &ViewerHandleSnapshot,
    steps: &[MovementTransitionStep<'_>],
    fallback_mode: PlayerMovementContinuityMode,
) -> PlayerMovementBatch {
    let Some(before) = before else {
        return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
    };
    if !before.compatible_predecessor_of(after) {
        return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
    }
    if before.through_event_sequence == after.through_event_sequence {
        if steps.is_empty() {
            let batch = PlayerMovementBatch {
                from_event_sequence: before.through_event_sequence.clone(),
                to_event_sequence: after.through_event_sequence.clone(),
                continuity_mode: PlayerMovementContinuityMode::Forward,
                events: Vec::new(),
                coin_flipped: false,
                die_rolled: false,
                handle_continuity: compute_stationary_continuity(
                    before,
                    after,
                    &BTreeSet::new(),
                    &BTreeSet::new(),
                    &BTreeSet::new(),
                    None,
                ),
            };
            return validated_or_reset(batch, roster, after, fallback_mode);
        }
        return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
    }
    if steps.is_empty()
        || steps.last().map(|s| &s.event_sequence) != Some(&after.through_event_sequence)
    {
        return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
    }
    let Some(first_expected) = before
        .through_event_sequence
        .checked_add(&Amount::from(1))
        .ok()
    else {
        return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
    };
    if steps[0].event_sequence != first_expected {
        return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
    }
    for pair in steps.windows(2) {
        let Ok(next_expected) = pair[0].event_sequence.checked_add(&Amount::from(1)) else {
            return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
        };
        if pair[1].event_sequence != next_expected {
            return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
        }
    }

    let mut projector = MovementProjector::new(roster, before, after, steps);
    for (step_idx, step) in steps.iter().enumerate() {
        projector.process_step(step_idx, step);
    }
    if let Some(last_step) = steps.last() {
        projector.emit_concealments(last_step.after, &after.through_event_sequence);
    }
    let batch = projector.finish(steps.last().map(|s| s.after));
    validated_or_reset(batch, roster, after, fallback_mode)
}

fn validated_or_reset(
    batch: PlayerMovementBatch,
    roster: &[NativeSeatBinding],
    after: &ViewerHandleSnapshot,
    fallback_mode: PlayerMovementContinuityMode,
) -> PlayerMovementBatch {
    let seats: Vec<Uuid> = roster.iter().map(|b| b.seat_id).collect();
    let current_objects: BTreeSet<PlayerHandle> = after.objects.values().cloned().collect();
    let current_stack: BTreeSet<PlayerHandle> = after.stack.values().cloned().collect();
    if batch.valid(
        &after.through_event_sequence,
        &current_objects,
        &current_stack,
        &seats,
    ) {
        batch
    } else {
        reset_movement_batch(after.through_event_sequence.clone(), fallback_mode)
    }
}

struct MovementProjector<'a> {
    roster: &'a [NativeSeatBinding],
    viewer_native: Option<SeatId>,
    before: &'a ViewerHandleSnapshot,
    after: &'a ViewerHandleSnapshot,
    /// Index of the step currently being processed (`0` = first step after `before`).
    current_step_idx: usize,
    /// Opaque batch-local handles for viewer-visible intermediate incarnations
    /// that neither existed in `before` nor survive into `after`.
    transient_objects: BTreeMap<ObjectId, PlayerHandle>,
    transient_stack: BTreeMap<StackEntryId, PlayerHandle>,
    /// Exact Exile `ObjectId`s associated with positively identified Meld
    /// instructions in this batch (never broad `CardId`s, so unrelated earlier
    /// concealed exiles of the same physical card can never match).
    meld_exile_object_ids: BTreeSet<ObjectId>,
    /// Exile object IDs proven to belong to a public Meld transition in this batch.
    exiled_by_card: BTreeMap<spellwake_engine::object_identity::CardId, GameObject>,
    meld_step_exiles: BTreeSet<ObjectId>,
    /// Libraries shuffled anywhere in this batch (pre-scanned to block pre-shuffle ->
    /// post-shuffle linkage against `after.objects` even when `ZoneChange` precedes `Shuffled`).
    batch_shuffled_libraries: BTreeSet<SeatId>,
    /// Libraries shuffled at or before the current occurrence.
    shuffled_libraries: BTreeSet<SeatId>,
    /// Previous/current handles already linked by a non-breaking event in `events`.
    linked_previous_handles: BTreeSet<PlayerHandle>,
    linked_current_handles: BTreeSet<PlayerHandle>,
    events: Vec<PlayerMovementEvent>,
    coin_flipped: bool,
    die_rolled: bool,
}

impl<'a> MovementProjector<'a> {
    fn new(
        roster: &'a [NativeSeatBinding],
        before: &'a ViewerHandleSnapshot,
        after: &'a ViewerHandleSnapshot,
        steps: &[MovementTransitionStep<'_>],
    ) -> Self {
        let viewer_native = roster
            .iter()
            .find(|b| b.seat_id == after.viewer_seat_id)
            .map(|b| b.native_seat);
        let mut batch_shuffled_libraries = BTreeSet::new();
        let mut meld_exile_object_ids = BTreeSet::new();
        for step in steps {
            for (idx, record) in step.journal.records.iter().enumerate() {
                if let RulesRecord::Event(ev) = record {
                    for occ in &ev.occurrences {
                        match &occ.value {
                            RulesOccurrence::Shuffled(shuffle) => {
                                batch_shuffled_libraries.insert(shuffle.player);
                            }
                            RulesOccurrence::ZoneChange(change)
                                if change.before.object.zone() == ObjectZone::Exile
                                    && change.after.object.zone() == ObjectZone::Battlefield =>
                            {
                                if let Some([c1, c2]) = change.after.object.meld_cards() {
                                    let arrival_source_id = change.before.object.id();
                                    // Match ONLY the single same-cause exile event that created
                                    // `arrival_source_id` (skipping intervening events like
                                    // melded planeswalker starting loyalty counters), then stop.
                                    for prev_record in step.journal.records[..idx].iter().rev() {
                                        let RulesRecord::Event(prev_ev) = prev_record else {
                                            continue;
                                        };
                                        if prev_ev.cause != ev.cause {
                                            continue;
                                        }
                                        let creates_arrival_source =
                                            prev_ev.occurrences.iter().any(|prev_occ| {
                                                matches!(
                                                    &prev_occ.value,
                                                    RulesOccurrence::ZoneChange(exile_change)
                                                        if exile_change.after.object.id()
                                                            == arrival_source_id
                                                            && exile_change.before.object.zone()
                                                                == ObjectZone::Battlefield
                                                            && exile_change.after.object.zone()
                                                                == ObjectZone::Exile
                                                            && matches!(
                                                                exile_change.reason,
                                                                ZoneReason::ExiledByEffect
                                                            )
                                                            && exile_change
                                                                .before
                                                                .object
                                                                .face_down()
                                                                .is_none()
                                                            && exile_change
                                                                .after
                                                                .object
                                                                .face_down()
                                                                .is_none()
                                                )
                                            });
                                        if !creates_arrival_source {
                                            continue;
                                        }
                                        for prev_occ in &prev_ev.occurrences {
                                            if let RulesOccurrence::ZoneChange(exile_change) =
                                                &prev_occ.value
                                                && exile_change.before.object.zone()
                                                    == ObjectZone::Battlefield
                                                && exile_change.after.object.zone()
                                                    == ObjectZone::Exile
                                                && matches!(
                                                    exile_change.reason,
                                                    ZoneReason::ExiledByEffect
                                                )
                                                && exile_change.before.object.face_down().is_none()
                                                && exile_change.after.object.face_down().is_none()
                                                && exile_change
                                                    .after
                                                    .object
                                                    .card_id()
                                                    .is_some_and(|cid| cid == c1 || cid == c2)
                                            {
                                                meld_exile_object_ids
                                                    .insert(exile_change.after.object.id());
                                            }
                                        }
                                        break;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Self {
            roster,
            viewer_native,
            before,
            after,
            current_step_idx: 0,
            transient_objects: BTreeMap::new(),
            transient_stack: BTreeMap::new(),
            meld_exile_object_ids,
            exiled_by_card: BTreeMap::new(),
            meld_step_exiles: BTreeSet::new(),
            batch_shuffled_libraries,
            shuffled_libraries: BTreeSet::new(),
            linked_previous_handles: BTreeSet::new(),
            linked_current_handles: BTreeSet::new(),
            events: Vec::new(),
            coin_flipped: false,
            die_rolled: false,
        }
    }

    fn app_seat(&self, native: SeatId) -> Option<Uuid> {
        self.roster
            .iter()
            .find(|entry| entry.native_seat == native)
            .map(|entry| entry.seat_id)
    }

    fn fresh_transient_handle(&self) -> Option<PlayerHandle> {
        PlayerHandle::try_from(format!("t1.{}", Uuid::new_v4())).ok()
    }

    fn full_disclosure(&self) -> bool {
        self.after.disclosure == NativeDisclosure::CompletedParticipant
    }

    fn spectator_hidden_hands(&self) -> bool {
        self.after.spectator == Some(false)
    }

    fn spectator_revealed_hands(&self) -> bool {
        self.after.spectator == Some(true)
    }

    fn can_view_private_seat(&self, owner: SeatId) -> bool {
        if self.full_disclosure() || self.spectator_revealed_hands() {
            return true;
        }
        if self.spectator_hidden_hands() {
            return false;
        }
        self.viewer_native == Some(owner)
    }

    fn library_shuffled(&self, seat: SeatId) -> bool {
        self.shuffled_libraries.contains(&seat) || self.batch_shuffled_libraries.contains(&seat)
    }

    /// True if `obj` in `state` is in a zone/face-state where the viewer is
    /// legitimately entitled to track an intermediate (mid-batch) incarnation.
    fn intermediate_object_trackable(&self, state: &GameState, obj: &GameObject) -> bool {
        let zone = obj.zone();
        if let ObjectZone::Library(seat) = zone
            && self.library_shuffled(seat)
        {
            return false;
        }
        if self.full_disclosure() {
            return true;
        }
        match zone {
            ObjectZone::Battlefield | ObjectZone::Stack => true,
            ObjectZone::Graveyard(_) => obj.face_down().is_none(),
            ObjectZone::Command => {
                if obj.face_down().is_some() {
                    return false;
                }
                if state.archenemy().is_some_and(|ae| {
                    !ae.is_face_up(obj.id())
                        && ae
                            .scheme_deck()
                            .iter()
                            .any(|card| card.object_id == obj.id())
                }) {
                    return false;
                }
                if state.planechase().is_some_and(|pc| {
                    (state.turn().is_none() && pc.is_active_plane(obj.id()))
                        || pc
                            .planar_deck()
                            .iter()
                            .any(|card| card.object_id == obj.id())
                }) {
                    return false;
                }
                true
            }
            ObjectZone::Exile => {
                // Positively identified Meld exile transitions within the same batch
                // (battlefield -> exile -> melded battlefield across two RulesEvents)
                // remain viewer-trackable even after exiting Exile in the same step.
                // Ordinary face-down or concealed exile objects NEVER enter
                // `meld_step_exiles` and still fail closed below.
                if self.meld_step_exiles.contains(&obj.id()) && obj.face_down().is_none() {
                    return true;
                }
                // `foretold_on` and `face_down_exile_viewer` only match while the
                // object is still in Exile in `state`; if it already exited Exile
                // within the same step, fail closed (`false`) so face-down exile
                // cards never receive a speculative transient handle.
                if !state
                    .execution()
                    .window()
                    .cards()
                    .get(obj.id())
                    .is_some_and(|current| current.zone() == ObjectZone::Exile)
                {
                    return false;
                }
                let foretold = state.execution().foretold_on(obj.id()).is_some();
                let fd_viewer = state.execution().face_down_exile_viewer(obj.id());
                if obj.face_down().is_some() || foretold || fd_viewer.is_some() {
                    if self.after.spectator.is_some() {
                        return false;
                    }
                    let Some(viewer) = self.viewer_native else {
                        return false;
                    };
                    (foretold && obj.owner() == viewer)
                        || fd_viewer == Some(viewer)
                        || (obj.face_down().is_some()
                            && (obj.controller() == Some(viewer)
                                || state
                                    .execution()
                                    .player_may_look_at_face_down(viewer, obj.id())))
                } else {
                    true
                }
            }
            ObjectZone::Hand(seat) => self.can_view_private_seat(seat),
            ObjectZone::Library(_)
            | ObjectZone::OutsideTheGame(_)
            | ObjectZone::Ante
            | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => false,
        }
    }

    fn resolve_source_object_handle(
        &self,
        state: &GameState,
        obj: &GameObject,
        zone: ObjectZone,
    ) -> Option<PlayerHandle> {
        if let ObjectZone::Library(seat) = zone
            && self.library_shuffled(seat)
        {
            return None;
        }
        // In multi-step batches (`current_step_idx > 0`), a temporary reveal active
        // at `self.before` (e.g. Thoughtseize / top-of-library reveal) may have ended
        // in an earlier step. Require `obj` to still be viewer-trackable in `step.before`
        // before authorizing a source handle across subsequent steps.
        if self.current_step_idx > 0 && !self.intermediate_object_trackable(state, obj) {
            return None;
        }
        if let Some(h) = self.transient_objects.get(&obj.id()) {
            return Some(h.clone());
        }
        if self.before.is_trackable(obj.id()) {
            return self.before.objects.get(&obj.id()).cloned();
        }
        None
    }

    fn resolve_dest_object_handle(
        &mut self,
        state: &GameState,
        obj: &GameObject,
        zone: ObjectZone,
    ) -> Option<PlayerHandle> {
        if let ObjectZone::Library(seat) = zone
            && self.library_shuffled(seat)
        {
            return None;
        }
        if self.after.is_trackable(obj.id())
            && let Some(h) = self.after.objects.get(&obj.id())
        {
            self.transient_objects.insert(obj.id(), h.clone());
            return Some(h.clone());
        }
        // If this object survives in `after.visible_objects` as Concealed
        // non-battlefield (e.g. face-down exile card unknown to viewer), it is
        // strictly anonymous and must never receive a transient handle.
        if self.after.visible_objects.contains(&obj.id()) && !self.after.is_trackable(obj.id()) {
            return None;
        }
        if let Some(h) = self.transient_objects.get(&obj.id()) {
            return Some(h.clone());
        }
        if self.intermediate_object_trackable(state, obj)
            && !self.after.objects.contains_key(&obj.id())
        {
            // Reuse the viewer's existing `before` handle when the object kept its
            // ObjectId and remains trackable at this intermediate step, avoiding
            // unnecessary transient handle churn before a later zone change.
            if self.before.is_trackable(obj.id())
                && let Some(before_handle) = self.before.objects.get(&obj.id())
            {
                self.transient_objects
                    .insert(obj.id(), before_handle.clone());
                return Some(before_handle.clone());
            }
            // Otherwise allocate a transient handle for an intermediate hop within this batch.
            if let Some(handle) = self.fresh_transient_handle() {
                self.transient_objects.insert(obj.id(), handle.clone());
                return Some(handle);
            }
        }
        None
    }

    fn resolve_source_stack_handle(&self, entry: StackEntryId) -> Option<PlayerHandle> {
        self.transient_stack
            .get(&entry)
            .cloned()
            .or_else(|| self.before.stack.get(&entry).cloned())
    }

    fn resolve_dest_stack_handle(&mut self, entry: StackEntryId) -> Option<PlayerHandle> {
        if let Some(h) = self.after.stack.get(&entry) {
            self.transient_stack.insert(entry, h.clone());
            return Some(h.clone());
        }
        if let Some(h) = self.transient_stack.get(&entry) {
            return Some(h.clone());
        }
        let handle = self.fresh_transient_handle()?;
        self.transient_stack.insert(entry, handle.clone());
        Some(handle)
    }

    fn build_object_endpoint(
        &self,
        handle: Option<PlayerHandle>,
        stack_handle: Option<PlayerHandle>,
        obj: &GameObject,
        position_hint: Option<PlayerMovementPositionHint>,
    ) -> Option<PlayerMovementEndpoint> {
        let owner_seat_id = self.app_seat(obj.owner())?;
        let controller_seat_id = obj.controller().and_then(|c| self.app_seat(c));
        let zone = map_zone(obj.zone());
        if handle.is_some() || stack_handle.is_some() {
            Some(PlayerMovementEndpoint {
                handle,
                stack_handle,
                zone,
                owner_seat_id,
                controller_seat_id,
                visibility: PlayerMovementVisibility::Known,
                position_hint,
                count: None,
            })
        } else {
            Some(PlayerMovementEndpoint {
                handle: None,
                stack_handle: None,
                zone,
                owner_seat_id,
                controller_seat_id: None,
                visibility: PlayerMovementVisibility::Anonymous,
                position_hint,
                count: Some(1),
            })
        }
    }

    fn build_anonymous_zone_endpoint(
        &self,
        zone: PlayerMovementZone,
        owner: SeatId,
        position_hint: Option<PlayerMovementPositionHint>,
        count: u32,
    ) -> Option<PlayerMovementEndpoint> {
        let owner_seat_id = self.app_seat(owner)?;
        Some(PlayerMovementEndpoint {
            handle: None,
            stack_handle: None,
            zone,
            owner_seat_id,
            controller_seat_id: None,
            visibility: PlayerMovementVisibility::Anonymous,
            position_hint,
            count: Some(count.max(1)),
        })
    }

    fn push_event(&mut self, event: PlayerMovementEvent) {
        if event.sources.is_empty() && event.destinations.is_empty() {
            return;
        }
        // Coalesce consecutive identical anonymous batch events within the same
        // event sequence (e.g. opponent draws N cards across per-card RulesEvents),
        // excluding whole-zone events (`shuffle`, `reorder`) whose counts are zone sizes.
        if event.breaks_continuity
            && !matches!(
                event.reason,
                PlayerMovementReason::Shuffle | PlayerMovementReason::Reorder
            )
            && event.sources.len() == 1
            && event.destinations.len() == 1
            && event.sources[0].visibility == PlayerMovementVisibility::Anonymous
            && event.destinations[0].visibility == PlayerMovementVisibility::Anonymous
            && let Some(prev) = self.events.last_mut()
            && prev.event_sequence == event.event_sequence
            && prev.category == event.category
            && prev.reason == event.reason
            && prev.breaks_continuity
            && prev.sources.len() == 1
            && prev.destinations.len() == 1
            && same_anonymous_shape(&prev.sources[0], &event.sources[0])
            && same_anonymous_shape(&prev.destinations[0], &event.destinations[0])
        {
            let src_add = event.sources[0].count.unwrap_or(1);
            let dst_add = event.destinations[0].count.unwrap_or(1);
            prev.sources[0].count =
                Some(prev.sources[0].count.unwrap_or(1).saturating_add(src_add));
            prev.destinations[0].count = Some(
                prev.destinations[0]
                    .count
                    .unwrap_or(1)
                    .saturating_add(dst_add),
            );
            return;
        }
        if !event.breaks_continuity && event.reason != PlayerMovementReason::CombatDamage {
            for ep in &event.sources {
                if let Some(h) = &ep.handle {
                    self.linked_previous_handles.insert(h.clone());
                }
                if let Some(h) = &ep.stack_handle {
                    self.linked_previous_handles.insert(h.clone());
                }
            }
            for ep in &event.destinations {
                if let Some(h) = &ep.handle {
                    self.linked_current_handles.insert(h.clone());
                }
                if let Some(h) = &ep.stack_handle {
                    self.linked_current_handles.insert(h.clone());
                }
            }
        }
        self.events.push(event);
    }

    fn process_step(&mut self, step_idx: usize, step: &MovementTransitionStep<'_>) {
        self.current_step_idx = step_idx;
        if step_idx > 0 {
            let cards = step.before.execution().window().cards();
            let hidden_ids: Vec<ObjectId> = self
                .transient_objects
                .keys()
                .copied()
                .filter(|id| {
                    cards
                        .get(*id)
                        .is_some_and(|obj| !self.intermediate_object_trackable(step.before, obj))
                })
                .collect();
            for id in hidden_ids {
                self.transient_objects.remove(&id);
            }
        }
        let seq = &step.event_sequence;
        let mut record_ordinal: u64 = 0;

        for record in &step.journal.records {
            record_ordinal += 1;
            match record {
                RulesRecord::CastAnnouncementReversed {
                    entry,
                    stack_object,
                    restored,
                } => {
                    let batch_id = format!("ev-{seq}-rev-{record_ordinal}");
                    let before_obj = step.before.execution().window().cards().get(*stack_object);
                    let after_obj = step.after.execution().window().cards().get(*restored);
                    if let (Some(b), Some(a)) = (before_obj, after_obj) {
                        let src_h = self.resolve_source_object_handle(step.before, b, b.zone());
                        let src_stack = self.resolve_source_stack_handle(*entry);
                        let dst_h = self.resolve_dest_object_handle(step.after, a, a.zone());
                        let breaks = (src_h.is_none() && src_stack.is_none()) || dst_h.is_none();
                        if let (Some(src), Some(dst)) = (
                            self.build_object_endpoint(src_h, src_stack, b, None),
                            self.build_object_endpoint(dst_h, None, a, None),
                        ) {
                            self.push_event(PlayerMovementEvent {
                                event_sequence: seq.clone(),
                                batch_id,
                                category: PlayerMovementCategory::Stack,
                                reason: PlayerMovementReason::ReturnToHand,
                                sources: vec![src],
                                destinations: vec![dst],
                                breaks_continuity: breaks,
                            });
                        }
                    }
                }
                RulesRecord::AttackDeclarationReversed { attackers, .. } => {
                    let batch_id = format!("ev-{seq}-atkrev-{record_ordinal}");
                    for &attacker in attackers {
                        self.emit_same_object_event(
                            seq,
                            &batch_id,
                            step,
                            attacker,
                            PlayerMovementCategory::Combat,
                            PlayerMovementReason::RemoveFromCombat,
                        );
                    }
                }
                RulesRecord::Event(rules_event) => {
                    let batch_id = format!("ev-{seq}-{}", rules_event.id.sequence());
                    self.process_rules_event(
                        seq,
                        &batch_id,
                        step,
                        &rules_event.cause,
                        &rules_event.occurrences,
                    );
                }
                _ => {}
            }
        }
    }

    fn process_rules_event(
        &mut self,
        seq: &Amount,
        batch_id: &str,
        step: &MovementTransitionStep<'_>,
        cause: &EventCause,
        occurrences: &[spellwake_engine::occurrence::EventOccurrence],
    ) {
        let mut stack_entry_for_cause: Option<StackEntryId> = match cause {
            EventCause::CastAnnouncement { entry }
            | EventCause::CastCompleted { entry }
            | EventCause::ResolutionCompleted { entry, .. }
            | EventCause::CounterSpell { target: entry, .. } => Some(*entry),
            _ => None,
        };
        if stack_entry_for_cause.is_none()
            && let Some(cast) = occurrences.iter().find_map(|occ| match &occ.value {
                RulesOccurrence::CastCompleted(c) => Some(c),
                _ => None,
            })
        {
            stack_entry_for_cause = Some(cast.entry());
        }

        for occ in occurrences {
            match &occ.value {
                RulesOccurrence::CoinFlipped { .. } => self.coin_flipped = true,
                RulesOccurrence::DieRolled { .. } => self.die_rolled = true,
                RulesOccurrence::ZoneChange(change) => {
                    self.project_zone_change(seq, batch_id, step, change, stack_entry_for_cause);
                }
                RulesOccurrence::PermanentLeftGame { before } => {
                    let b = &before.object;
                    let src_h = self.resolve_source_object_handle(step.before, b, b.zone());
                    if let Some(src) = self.build_object_endpoint(src_h, None, b, None) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Zone,
                            reason: PlayerMovementReason::ZoneChange,
                            sources: vec![src],
                            destinations: vec![],
                            breaks_continuity: true,
                        });
                    }
                }
                RulesOccurrence::StatusChange { change, .. } => {
                    let reason = if change.before.tapped() == Some(false)
                        && change.after.tapped() == Some(true)
                    {
                        Some(PlayerMovementReason::Tap)
                    } else if change.before.tapped() == Some(true)
                        && change.after.tapped() == Some(false)
                    {
                        Some(PlayerMovementReason::Untap)
                    } else if change.before.face_down().is_none()
                        && change.after.face_down().is_some()
                    {
                        Some(PlayerMovementReason::TurnFaceDown)
                    } else if change.before.face_down().is_some()
                        && change.after.face_down().is_none()
                    {
                        Some(PlayerMovementReason::TurnFaceUp)
                    } else {
                        None
                    };
                    if let Some(reason) = reason {
                        self.emit_pair_event(
                            seq,
                            batch_id,
                            step,
                            (&change.before, &change.after),
                            PlayerMovementCategory::BattlefieldState,
                            reason,
                        );
                    }
                }
                RulesOccurrence::Transformed { before, after } => {
                    self.emit_pair_event(
                        seq,
                        batch_id,
                        step,
                        (&before.object, &after.object),
                        PlayerMovementCategory::BattlefieldState,
                        PlayerMovementReason::Transform,
                    );
                }
                RulesOccurrence::TurnedFaceUp { before, after, .. }
                | RulesOccurrence::TurnedFaceUpByEffect { before, after } => {
                    self.emit_pair_event(
                        seq,
                        batch_id,
                        step,
                        (&before.object, &after.object),
                        PlayerMovementCategory::BattlefieldState,
                        PlayerMovementReason::TurnFaceUp,
                    );
                }
                RulesOccurrence::AttackersDeclared { membership, .. } => {
                    for entry in membership {
                        self.emit_same_object_event(
                            seq,
                            batch_id,
                            step,
                            entry.combatant().object(),
                            PlayerMovementCategory::Combat,
                            PlayerMovementReason::DeclareAttacker,
                        );
                    }
                }
                RulesOccurrence::BlockersDeclared { membership, .. } => {
                    for entry in membership {
                        self.emit_same_object_event(
                            seq,
                            batch_id,
                            step,
                            entry.combatant().object(),
                            PlayerMovementCategory::Combat,
                            PlayerMovementReason::DeclareBlocker,
                        );
                    }
                }
                RulesOccurrence::DamageDealt { damage, kind, .. }
                    if *kind == DamageKind::Combat =>
                {
                    let src_ep = match &damage.source {
                        DamageSource::Object { object, .. } => {
                            let h = self
                                .resolve_dest_object_handle(step.after, object, object.zone())
                                .or_else(|| {
                                    self.resolve_source_object_handle(
                                        step.before,
                                        object,
                                        object.zone(),
                                    )
                                });
                            self.build_object_endpoint(h, None, object, None)
                        }
                        DamageSource::SpellCopy { entry, controller } => {
                            let stack_h = self
                                .resolve_dest_stack_handle(*entry)
                                .or_else(|| self.resolve_source_stack_handle(*entry));
                            stack_h.and_then(|h| {
                                let seat = self.app_seat(*controller)?;
                                Some(PlayerMovementEndpoint {
                                    handle: None,
                                    stack_handle: Some(h),
                                    zone: PlayerMovementZone::Stack,
                                    owner_seat_id: seat,
                                    controller_seat_id: Some(seat),
                                    visibility: PlayerMovementVisibility::Known,
                                    position_hint: None,
                                    count: None,
                                })
                            })
                        }
                        DamageSource::Emblem { .. } => None,
                    };
                    let dst_ep = match damage.target {
                        DamageRecipient::Creature(obj_id)
                        | DamageRecipient::Planeswalker(obj_id)
                        | DamageRecipient::Battle(obj_id) => step
                            .after
                            .execution()
                            .window()
                            .cards()
                            .get(obj_id)
                            .or_else(|| step.before.execution().window().cards().get(obj_id))
                            .and_then(|obj| {
                                let h = self
                                    .resolve_dest_object_handle(step.after, obj, obj.zone())
                                    .or_else(|| {
                                        self.resolve_source_object_handle(
                                            step.before,
                                            obj,
                                            obj.zone(),
                                        )
                                    });
                                self.build_object_endpoint(h, None, obj, None)
                            }),
                        DamageRecipient::Player(seat) => self.build_anonymous_zone_endpoint(
                            PlayerMovementZone::Outside,
                            seat,
                            None,
                            1,
                        ),
                    };
                    if let (Some(src), Some(dst)) = (src_ep, dst_ep) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Combat,
                            reason: PlayerMovementReason::CombatDamage,
                            sources: vec![src],
                            destinations: vec![dst],
                            breaks_continuity: false,
                        });
                    }
                }
                RulesOccurrence::CombatantsRemoved { participants } => {
                    for combatant in participants {
                        self.emit_same_object_event(
                            seq,
                            batch_id,
                            step,
                            combatant.object(),
                            PlayerMovementCategory::Combat,
                            PlayerMovementReason::RemoveFromCombat,
                        );
                    }
                }
                RulesOccurrence::PermanentRegenerated {
                    object,
                    removed_from_combat: true,
                    ..
                } => {
                    self.emit_same_object_event(
                        seq,
                        batch_id,
                        step,
                        *object,
                        PlayerMovementCategory::Combat,
                        PlayerMovementReason::RemoveFromCombat,
                    );
                }
                RulesOccurrence::TokenCreated { after, .. } => {
                    let obj = &after.object;
                    let dst_h = self.resolve_dest_object_handle(step.after, obj, obj.zone());
                    let breaks = dst_h.is_none();
                    if let Some(dst) = self.build_object_endpoint(dst_h, None, obj, None) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Creation,
                            reason: PlayerMovementReason::TokenCreated,
                            sources: vec![],
                            destinations: vec![dst],
                            breaks_continuity: breaks,
                        });
                    }
                }
                RulesOccurrence::TokenCeased { object } => {
                    let src_h =
                        self.resolve_source_object_handle(step.before, object, object.zone());
                    if let Some(src) = self.build_object_endpoint(src_h, None, object, None) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Creation,
                            reason: PlayerMovementReason::CopyCeased,
                            sources: vec![src],
                            destinations: vec![],
                            breaks_continuity: true,
                        });
                    }
                }
                RulesOccurrence::CopyCreated {
                    entry, controller, ..
                }
                | RulesOccurrence::AbilityCopied {
                    entry, controller, ..
                } => {
                    if let Some(seat_id) = self.app_seat(*controller) {
                        let stack_h = self.resolve_dest_stack_handle(*entry);
                        let visibility = if stack_h.is_some() {
                            PlayerMovementVisibility::Known
                        } else {
                            PlayerMovementVisibility::Anonymous
                        };
                        let breaks = stack_h.is_none();
                        let dst = PlayerMovementEndpoint {
                            handle: None,
                            stack_handle: stack_h,
                            zone: PlayerMovementZone::Stack,
                            owner_seat_id: seat_id,
                            controller_seat_id: Some(seat_id),
                            visibility,
                            position_hint: None,
                            count: breaks.then_some(1),
                        };
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Creation,
                            reason: PlayerMovementReason::SpellCopyCreated,
                            sources: vec![],
                            destinations: vec![dst],
                            breaks_continuity: breaks,
                        });
                    }
                }
                RulesOccurrence::CopyCeased { copy } => {
                    if let Some(owner_seat_id) = self.app_seat(copy.owner) {
                        let stack_h = self.resolve_source_stack_handle(copy.id);
                        let obj_h = copy.permanent_object.and_then(|id| {
                            self.transient_objects.get(&id).cloned().or_else(|| {
                                self.before
                                    .is_trackable(id)
                                    .then(|| self.before.objects.get(&id).cloned())
                                    .flatten()
                            })
                        });
                        let known = stack_h.is_some() || obj_h.is_some();
                        let src = PlayerMovementEndpoint {
                            handle: obj_h,
                            stack_handle: stack_h,
                            zone: map_zone(copy.zone),
                            owner_seat_id,
                            controller_seat_id: copy.controller.and_then(|c| self.app_seat(c)),
                            visibility: if known {
                                PlayerMovementVisibility::Known
                            } else {
                                PlayerMovementVisibility::Anonymous
                            },
                            position_hint: None,
                            count: (!known).then_some(1),
                        };
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Creation,
                            reason: PlayerMovementReason::CopyCeased,
                            sources: vec![src],
                            destinations: vec![],
                            breaks_continuity: true,
                        });
                    }
                }
                RulesOccurrence::AttachmentChanged {
                    source,
                    before,
                    after,
                } => {
                    let reason = if after.is_some() {
                        Some(PlayerMovementReason::Attach)
                    } else if before.is_some() {
                        Some(PlayerMovementReason::Detach)
                    } else {
                        None
                    };
                    if let Some(reason) = reason {
                        self.emit_same_object_event(
                            seq,
                            batch_id,
                            step,
                            *source,
                            PlayerMovementCategory::Relationship,
                            reason,
                        );
                    }
                }
                RulesOccurrence::ControllerChanged(change) => {
                    self.emit_pair_event(
                        seq,
                        batch_id,
                        step,
                        (&change.before, &change.after),
                        PlayerMovementCategory::Relationship,
                        PlayerMovementReason::ControlChange,
                    );
                }
                RulesOccurrence::Mutated { permanent } => {
                    let host_before = step
                        .before
                        .execution()
                        .window()
                        .cards()
                        .get(*permanent)
                        .or_else(|| step.after.execution().window().cards().get(*permanent));
                    let host_after = step
                        .after
                        .execution()
                        .window()
                        .cards()
                        .get(*permanent)
                        .or(host_before);
                    if let (Some(hb), Some(ha)) = (host_before, host_after) {
                        let mut sources = Vec::new();
                        if let Some(entry_id) = stack_entry_for_cause
                            && let Some(stack_ep) =
                                self.stack_entry_endpoint_before(step.before, entry_id)
                        {
                            sources.push(stack_ep);
                        }
                        let hb_h = self.resolve_source_object_handle(step.before, hb, hb.zone());
                        if let Some(host_src) = self.build_object_endpoint(hb_h, None, hb, None) {
                            sources.push(host_src);
                        }
                        let ha_h = self.resolve_dest_object_handle(step.after, ha, ha.zone());
                        let breaks = ha_h.is_none()
                            || sources
                                .iter()
                                .any(|s| s.visibility == PlayerMovementVisibility::Anonymous);
                        if let Some(dst) = self.build_object_endpoint(ha_h, None, ha, None) {
                            self.push_event(PlayerMovementEvent {
                                event_sequence: seq.clone(),
                                batch_id: batch_id.to_owned(),
                                category: PlayerMovementCategory::Relationship,
                                reason: PlayerMovementReason::Merge,
                                sources,
                                destinations: vec![dst],
                                breaks_continuity: breaks,
                            });
                        }
                    }
                }
                RulesOccurrence::Shuffled(record) => {
                    self.shuffled_libraries.insert(record.player);
                    // Purge any transient handles that belonged to this shuffled library.
                    for id in &record.before {
                        self.transient_objects.remove(id);
                    }
                    for id in &record.after {
                        self.transient_objects.remove(id);
                    }
                    let count = u32::try_from(record.after.len().max(1)).unwrap_or(u32::MAX);
                    if let (Some(src), Some(dst)) = (
                        self.build_anonymous_zone_endpoint(
                            PlayerMovementZone::Library,
                            record.player,
                            Some(PlayerMovementPositionHint::Unknown),
                            count,
                        ),
                        self.build_anonymous_zone_endpoint(
                            PlayerMovementZone::Library,
                            record.player,
                            Some(PlayerMovementPositionHint::Unknown),
                            count,
                        ),
                    ) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Hidden,
                            reason: PlayerMovementReason::Shuffle,
                            sources: vec![src],
                            destinations: vec![dst],
                            breaks_continuity: true,
                        });
                    }
                }
                RulesOccurrence::LibraryAction(action) => {
                    // Mill and Surveil graveyard moves already emit ZoneChange occurrences;
                    // project hidden library bottoming and top-reordering here anonymously.
                    if action.kind != LibraryActionKind::Mill {
                        let bottom_count =
                            u32::try_from(action.bottom_top_first.len()).unwrap_or(u32::MAX);
                        if bottom_count > 0
                            && let (Some(src), Some(dst)) = (
                                self.build_anonymous_zone_endpoint(
                                    PlayerMovementZone::Library,
                                    action.player,
                                    Some(PlayerMovementPositionHint::Top),
                                    bottom_count,
                                ),
                                self.build_anonymous_zone_endpoint(
                                    PlayerMovementZone::Library,
                                    action.player,
                                    Some(PlayerMovementPositionHint::Bottom),
                                    bottom_count,
                                ),
                            )
                        {
                            self.push_event(PlayerMovementEvent {
                                event_sequence: seq.clone(),
                                batch_id: batch_id.to_owned(),
                                category: PlayerMovementCategory::Hidden,
                                reason: PlayerMovementReason::PutBottom,
                                sources: vec![src],
                                destinations: vec![dst],
                                breaks_continuity: true,
                            });
                        }
                        let top_count = u32::try_from(action.top_first.len()).unwrap_or(u32::MAX);
                        if top_count > 1
                            && let (Some(src), Some(dst)) = (
                                self.build_anonymous_zone_endpoint(
                                    PlayerMovementZone::Library,
                                    action.player,
                                    Some(PlayerMovementPositionHint::Top),
                                    top_count,
                                ),
                                self.build_anonymous_zone_endpoint(
                                    PlayerMovementZone::Library,
                                    action.player,
                                    Some(PlayerMovementPositionHint::Top),
                                    top_count,
                                ),
                            )
                        {
                            self.push_event(PlayerMovementEvent {
                                event_sequence: seq.clone(),
                                batch_id: batch_id.to_owned(),
                                category: PlayerMovementCategory::Hidden,
                                reason: PlayerMovementReason::Reorder,
                                sources: vec![src],
                                destinations: vec![dst],
                                breaks_continuity: true,
                            });
                        }
                    }
                }
                RulesOccurrence::HandCardRevealed { object }
                | RulesOccurrence::FaceDownRevealed { object }
                | RulesOccurrence::LibraryCardRevealed { object } => {
                    self.emit_reveal_event(seq, batch_id, step, object);
                }
                RulesOccurrence::MiracleRevealed { object } => {
                    self.emit_reveal_event(seq, batch_id, step, &object.object);
                }
                RulesOccurrence::CastCompleted(cast) => {
                    let obj = &cast.spell().object;
                    let src_h = self.resolve_source_object_handle(step.before, obj, obj.zone());
                    let dst_h = self.resolve_dest_object_handle(step.after, obj, obj.zone());
                    let src_stack = self.resolve_source_stack_handle(cast.entry());
                    let dst_stack = self.resolve_dest_stack_handle(cast.entry());
                    let breaks = (src_h.is_none() && src_stack.is_none())
                        || (dst_h.is_none() && dst_stack.is_none());
                    if let (Some(src), Some(dst)) = (
                        self.build_object_endpoint(src_h, src_stack, obj, None),
                        self.build_object_endpoint(dst_h, dst_stack, obj, None),
                    ) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Stack,
                            reason: PlayerMovementReason::CastCommit,
                            sources: vec![src],
                            destinations: vec![dst],
                            breaks_continuity: breaks,
                        });
                    }
                }
                RulesOccurrence::AbilityCountered { entry } => {
                    if let Some(src) = self.stack_entry_endpoint_before(step.before, *entry) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Stack,
                            reason: PlayerMovementReason::Counter,
                            sources: vec![src],
                            destinations: vec![],
                            breaks_continuity: true,
                        });
                    }
                }
                RulesOccurrence::EntryCompleted {
                    entry,
                    controller,
                    kind,
                    ..
                } => {
                    // Card-backed spells emit their own ZoneChange(PermanentResolution / ResolutionExit).
                    // Emit stack resolution for abilities / non-card copies that have no ZoneChange.
                    let is_ability_or_copy = !matches!(kind, StackKind::CardSpell(_));
                    if is_ability_or_copy && let Some(seat_id) = self.app_seat(*controller) {
                        let stack_h = self.resolve_source_stack_handle(*entry);
                        let known = stack_h.is_some();
                        let src = PlayerMovementEndpoint {
                            handle: None,
                            stack_handle: stack_h,
                            zone: PlayerMovementZone::Stack,
                            owner_seat_id: seat_id,
                            controller_seat_id: Some(seat_id),
                            visibility: if known {
                                PlayerMovementVisibility::Known
                            } else {
                                PlayerMovementVisibility::Anonymous
                            },
                            position_hint: None,
                            count: (!known).then_some(1),
                        };
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Stack,
                            reason: PlayerMovementReason::ResolveSpell,
                            sources: vec![src],
                            destinations: vec![],
                            breaks_continuity: true,
                        });
                    }
                }
                RulesOccurrence::EmblemCreated { emblem } => {
                    if let Some(dst) = self.build_anonymous_zone_endpoint(
                        PlayerMovementZone::Command,
                        emblem.controller,
                        None,
                        1,
                    ) {
                        self.push_event(PlayerMovementEvent {
                            event_sequence: seq.clone(),
                            batch_id: batch_id.to_owned(),
                            category: PlayerMovementCategory::Creation,
                            reason: PlayerMovementReason::TokenCreated,
                            sources: vec![],
                            destinations: vec![dst],
                            breaks_continuity: true,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn project_zone_change(
        &mut self,
        seq: &Amount,
        batch_id: &str,
        step: &MovementTransitionStep<'_>,
        change: &ZoneOccurrence,
        cause_stack_entry: Option<StackEntryId>,
    ) {
        let before_obj = &change.before.object;
        let after_obj = &change.after.object;
        let is_split = !change.additional_arrivals.is_empty();
        let meld_pair = (before_obj.zone() == ObjectZone::Exile
            && after_obj.zone() == ObjectZone::Battlefield)
            .then(|| after_obj.meld_cards())
            .flatten();

        let (category, reason, src_hint, dst_hint) = if is_split {
            (
                PlayerMovementCategory::Relationship,
                PlayerMovementReason::Separate,
                None,
                dest_position_hint(&change.reason, after_obj.zone()),
            )
        } else if meld_pair.is_some() {
            (
                PlayerMovementCategory::Relationship,
                PlayerMovementReason::Merge,
                None,
                dest_position_hint(&change.reason, after_obj.zone()),
            )
        } else {
            classify_zone_reason(&change.reason, before_obj.zone(), after_obj.zone())
        };

        let src_h = self.resolve_source_object_handle(step.before, before_obj, before_obj.zone());
        let src_stack = if before_obj.zone() == ObjectZone::Stack {
            cause_stack_entry.and_then(|e| self.resolve_source_stack_handle(e))
        } else {
            None
        };
        let Some(src_ep) = self.build_object_endpoint(src_h, src_stack, before_obj, src_hint)
        else {
            return;
        };

        let mut sources = vec![src_ep];
        if let Some([first_card, second_card]) = meld_pair {
            let partner_card = if before_obj.card_id() == Some(first_card) {
                second_card
            } else {
                first_card
            };
            let partner_obj = self.exiled_by_card.get(&partner_card).cloned().or_else(|| {
                step.before
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .find(|obj| {
                        obj.card_id() == Some(partner_card) && obj.zone() == ObjectZone::Exile
                    })
                    .cloned()
            });
            if let Some(partner) = partner_obj {
                let p_h = self.resolve_source_object_handle(step.before, &partner, partner.zone());
                if let Some(p_ep) = self.build_object_endpoint(p_h, None, &partner, None) {
                    sources.push(p_ep);
                }
            }
        }

        // Record positively identified Meld exile `ObjectId`s BEFORE resolving
        // destination handles so `intermediate_object_trackable` grants transient
        // continuity ONLY to the exact exile incarnations created by the meld
        // instruction — never to unrelated earlier or concealed exiles.
        let is_verified_meld_exile = self.meld_exile_object_ids.contains(&after_obj.id())
            && after_obj.zone() == ObjectZone::Exile
            && before_obj.face_down().is_none()
            && after_obj.face_down().is_none()
            && step
                .after
                .execution()
                .face_down_exile_viewer(after_obj.id())
                .is_none()
            && step.after.execution().foretold_on(after_obj.id()).is_none();
        if is_verified_meld_exile {
            self.meld_step_exiles.insert(after_obj.id());
            if let Some(card_id) = after_obj.card_id() {
                self.exiled_by_card.insert(card_id, after_obj.clone());
            }
        } else if before_obj.zone() == ObjectZone::Exile
            && let Some(card_id) = before_obj.card_id()
            && self
                .exiled_by_card
                .get(&card_id)
                .is_some_and(|e| e.id() == before_obj.id())
        {
            self.exiled_by_card.remove(&card_id);
        }

        let mut destinations = Vec::with_capacity(1 + change.additional_arrivals.len());
        let concealed_foretell = matches!(change.reason, ZoneReason::Foretell)
            && !self.can_view_private_seat(after_obj.owner());
        let dst_h = if concealed_foretell {
            None
        } else {
            self.resolve_dest_object_handle(step.after, after_obj, after_obj.zone())
        };
        let dst_stack = if after_obj.zone() == ObjectZone::Stack {
            cause_stack_entry.and_then(|e| self.resolve_dest_stack_handle(e))
        } else {
            None
        };
        if let Some(dst_ep) = self.build_object_endpoint(dst_h, dst_stack, after_obj, dst_hint) {
            destinations.push(dst_ep);
        }

        for extra in &change.additional_arrivals {
            let extra_obj = &extra.object;
            let eh = self.resolve_dest_object_handle(step.after, extra_obj, extra_obj.zone());
            let ehint = dest_position_hint(&change.reason, extra_obj.zone());
            if let Some(ep) = self.build_object_endpoint(eh, None, extra_obj, ehint) {
                destinations.push(ep);
            }
        }

        let source_anonymous = sources
            .iter()
            .any(|ep| ep.visibility == PlayerMovementVisibility::Anonymous);
        let any_dest_anonymous = destinations
            .iter()
            .any(|ep| ep.visibility == PlayerMovementVisibility::Anonymous);
        let crossed_shuffled_library = matches!(before_obj.zone(), ObjectZone::Library(s) if self.library_shuffled(s))
            || matches!(after_obj.zone(), ObjectZone::Library(s) if self.library_shuffled(s));

        let breaks_continuity = source_anonymous
            || any_dest_anonymous
            || destinations.is_empty()
            || crossed_shuffled_library;

        self.push_event(PlayerMovementEvent {
            event_sequence: seq.clone(),
            batch_id: batch_id.to_owned(),
            category,
            reason,
            sources,
            destinations,
            breaks_continuity,
        });
    }

    fn emit_pair_event(
        &mut self,
        seq: &Amount,
        batch_id: &str,
        step: &MovementTransitionStep<'_>,
        objects: (&GameObject, &GameObject),
        category: PlayerMovementCategory,
        reason: PlayerMovementReason,
    ) {
        let (before_obj, after_obj) = objects;
        let src_h = self.resolve_source_object_handle(step.before, before_obj, before_obj.zone());
        let dst_h = self.resolve_dest_object_handle(step.after, after_obj, after_obj.zone());
        let breaks = src_h.is_none() || dst_h.is_none();
        if let (Some(src), Some(dst)) = (
            self.build_object_endpoint(src_h, None, before_obj, None),
            self.build_object_endpoint(dst_h, None, after_obj, None),
        ) {
            self.push_event(PlayerMovementEvent {
                event_sequence: seq.clone(),
                batch_id: batch_id.to_owned(),
                category,
                reason,
                sources: vec![src],
                destinations: vec![dst],
                breaks_continuity: breaks,
            });
        }
    }

    fn emit_same_object_event(
        &mut self,
        seq: &Amount,
        batch_id: &str,
        step: &MovementTransitionStep<'_>,
        id: ObjectId,
        category: PlayerMovementCategory,
        reason: PlayerMovementReason,
    ) {
        let before_obj = step
            .before
            .execution()
            .window()
            .cards()
            .get(id)
            .or_else(|| step.after.execution().window().cards().get(id));
        let after_obj = step
            .after
            .execution()
            .window()
            .cards()
            .get(id)
            .or(before_obj);
        if let (Some(b), Some(a)) = (before_obj, after_obj) {
            self.emit_pair_event(seq, batch_id, step, (b, a), category, reason);
        }
    }

    fn emit_reveal_event(
        &mut self,
        seq: &Amount,
        batch_id: &str,
        step: &MovementTransitionStep<'_>,
        obj: &GameObject,
    ) {
        let src_h = self.resolve_source_object_handle(step.before, obj, obj.zone());
        let dst_h = self.resolve_dest_object_handle(step.after, obj, obj.zone());
        // Revealing a previously hidden card never links it to a hidden hand/library slot.
        let breaks = src_h.is_none() || dst_h.is_none();
        if let (Some(src), Some(dst)) = (
            self.build_object_endpoint(src_h, None, obj, None),
            self.build_object_endpoint(dst_h, None, obj, None),
        ) {
            self.push_event(PlayerMovementEvent {
                event_sequence: seq.clone(),
                batch_id: batch_id.to_owned(),
                category: PlayerMovementCategory::Hidden,
                reason: PlayerMovementReason::Reveal,
                sources: vec![src],
                destinations: vec![dst],
                breaks_continuity: breaks,
            });
        }
    }

    fn stack_entry_endpoint_before(
        &self,
        before_state: &GameState,
        entry_id: StackEntryId,
    ) -> Option<PlayerMovementEndpoint> {
        let window = before_state.execution().window();
        let entry = window
            .entries()
            .iter()
            .chain(window.resolving())
            .find(|e| e.id() == entry_id)?;
        let owner_seat_id = self.app_seat(entry.controller())?;
        let stack_h = self.resolve_source_stack_handle(entry_id);
        let obj_h = match entry.kind() {
            StackKind::CardSpell(id) => self.transient_objects.get(id).cloned().or_else(|| {
                self.before
                    .is_trackable(*id)
                    .then(|| self.before.objects.get(id).cloned())
                    .flatten()
            }),
            _ => None,
        };
        let known = stack_h.is_some() || obj_h.is_some();
        Some(PlayerMovementEndpoint {
            handle: obj_h,
            stack_handle: stack_h,
            zone: PlayerMovementZone::Stack,
            owner_seat_id,
            controller_seat_id: Some(owner_seat_id),
            visibility: if known {
                PlayerMovementVisibility::Known
            } else {
                PlayerMovementVisibility::Anonymous
            },
            position_hint: None,
            count: (!known).then_some(1),
        })
    }

    /// Detect objects that stayed at the same `ObjectId` in a hidden zone (e.g.
    /// opponent's hand or library) but stopped being visible to this viewer,
    /// emitting an explicit `conceal` event with `breaksContinuity: true`.
    fn emit_concealments(&mut self, final_state: &GameState, seq: &Amount) {
        let batch_id = format!("ev-{seq}-conceal");
        let cards = final_state.execution().window().cards();
        for (&obj_id, before_handle) in &self.before.objects {
            if !self.before.is_trackable(obj_id) || self.after.is_trackable(obj_id) {
                continue;
            }
            let Some(after_obj) = cards.get(obj_id) else {
                continue;
            };
            let Some(owner_seat_id) = self.app_seat(after_obj.owner()) else {
                continue;
            };
            let zone = map_zone(after_obj.zone());
            let src = PlayerMovementEndpoint {
                handle: Some(before_handle.clone()),
                stack_handle: None,
                zone,
                owner_seat_id,
                controller_seat_id: after_obj.controller().and_then(|c| self.app_seat(c)),
                visibility: PlayerMovementVisibility::Known,
                position_hint: None,
                count: None,
            };
            let dst = PlayerMovementEndpoint {
                handle: None,
                stack_handle: None,
                zone,
                owner_seat_id,
                controller_seat_id: None,
                visibility: PlayerMovementVisibility::Anonymous,
                position_hint: None,
                count: Some(1),
            };
            self.push_event(PlayerMovementEvent {
                event_sequence: seq.clone(),
                batch_id: batch_id.clone(),
                category: PlayerMovementCategory::Hidden,
                reason: PlayerMovementReason::Conceal,
                sources: vec![src],
                destinations: vec![dst],
                breaks_continuity: true,
            });
        }
    }

    fn finish(self, final_state: Option<&GameState>) -> PlayerMovementBatch {
        let all_shuffled: BTreeSet<SeatId> = self
            .shuffled_libraries
            .union(&self.batch_shuffled_libraries)
            .copied()
            .collect();
        let handle_continuity = compute_stationary_continuity(
            self.before,
            self.after,
            &all_shuffled,
            &self.linked_previous_handles,
            &self.linked_current_handles,
            final_state,
        );
        PlayerMovementBatch {
            from_event_sequence: self.before.through_event_sequence.clone(),
            to_event_sequence: self.after.through_event_sequence.clone(),
            continuity_mode: PlayerMovementContinuityMode::Forward,
            events: self.events,
            coin_flipped: self.coin_flipped,
            die_rolled: self.die_rolled,
            handle_continuity,
        }
    }
}

fn compute_stationary_continuity(
    before: &ViewerHandleSnapshot,
    after: &ViewerHandleSnapshot,
    shuffled_libraries: &BTreeSet<SeatId>,
    already_linked_prev: &BTreeSet<PlayerHandle>,
    already_linked_curr: &BTreeSet<PlayerHandle>,
    final_state: Option<&GameState>,
) -> Vec<PlayerHandleContinuity> {
    let mut links = Vec::new();
    for (&obj_id, after_handle) in &after.objects {
        if !before.is_trackable(obj_id) || !after.is_trackable(obj_id) {
            continue;
        }
        let Some(before_handle) = before.objects.get(&obj_id) else {
            continue;
        };
        if before_handle == after_handle
            || already_linked_prev.contains(before_handle)
            || already_linked_curr.contains(after_handle)
        {
            continue;
        }
        if let Some(state) = final_state
            && let Some(obj) = state.execution().window().cards().get(obj_id)
            && let ObjectZone::Library(seat) = obj.zone()
            && shuffled_libraries.contains(&seat)
        {
            continue;
        }
        // Never link across library unless verified unshuffled above; concealed libraries
        // aren't trackable anyway unless top-revealed.
        if after.object_zones.get(&obj_id) == Some(&PlayerMovementZone::Library)
            && !shuffled_libraries.is_empty()
            && final_state.is_none()
        {
            continue;
        }
        links.push(PlayerHandleContinuity {
            previous_handle: before_handle.clone(),
            current_handle: after_handle.clone(),
        });
    }
    for (&entry_id, after_handle) in &after.stack {
        let Some(before_handle) = before.stack.get(&entry_id) else {
            continue;
        };
        if before_handle == after_handle
            || already_linked_prev.contains(before_handle)
            || already_linked_curr.contains(after_handle)
        {
            continue;
        }
        links.push(PlayerHandleContinuity {
            previous_handle: before_handle.clone(),
            current_handle: after_handle.clone(),
        });
    }
    links.sort_by(|a, b| {
        a.previous_handle
            .cmp(&b.previous_handle)
            .then_with(|| a.current_handle.cmp(&b.current_handle))
    });
    links
}

fn same_anonymous_shape(a: &PlayerMovementEndpoint, b: &PlayerMovementEndpoint) -> bool {
    a.visibility == PlayerMovementVisibility::Anonymous
        && b.visibility == PlayerMovementVisibility::Anonymous
        && a.handle.is_none()
        && b.handle.is_none()
        && a.stack_handle.is_none()
        && b.stack_handle.is_none()
        && a.zone == b.zone
        && a.owner_seat_id == b.owner_seat_id
        && a.controller_seat_id == b.controller_seat_id
        && a.position_hint == b.position_hint
}

fn map_zone(zone: ObjectZone) -> PlayerMovementZone {
    match zone {
        ObjectZone::Library(_) => PlayerMovementZone::Library,
        ObjectZone::Hand(_) => PlayerMovementZone::Hand,
        ObjectZone::Battlefield => PlayerMovementZone::Battlefield,
        ObjectZone::Graveyard(_) => PlayerMovementZone::Graveyard,
        ObjectZone::Stack => PlayerMovementZone::Stack,
        ObjectZone::Exile => PlayerMovementZone::Exile,
        ObjectZone::Command => PlayerMovementZone::Command,
        ObjectZone::OutsideTheGame(_)
        | ObjectZone::Ante
        | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => PlayerMovementZone::Outside,
    }
}

fn dest_position_hint(reason: &ZoneReason, dest: ObjectZone) -> Option<PlayerMovementPositionHint> {
    if !matches!(dest, ObjectZone::Library(_)) {
        return None;
    }
    match reason {
        ZoneReason::PutIntoOwnersLibrary(LibraryPlacement::Top) => {
            Some(PlayerMovementPositionHint::Top)
        }
        ZoneReason::PutIntoOwnersLibrary(
            LibraryPlacement::Bottom | LibraryPlacement::BottomRandom,
        )
        | ZoneReason::ExiledCardsToLibraryBottom
        | ZoneReason::Opening(OpeningMovePhase::ChargedBottom) => {
            Some(PlayerMovementPositionHint::Bottom)
        }
        _ => Some(PlayerMovementPositionHint::Unknown),
    }
}

fn classify_zone_reason(
    reason: &ZoneReason,
    src: ObjectZone,
    dst: ObjectZone,
) -> (
    PlayerMovementCategory,
    PlayerMovementReason,
    Option<PlayerMovementPositionHint>,
    Option<PlayerMovementPositionHint>,
) {
    let src_lib = matches!(src, ObjectZone::Library(_));
    let dst_hint = dest_position_hint(reason, dst);
    match reason {
        ZoneReason::Draw { .. } => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Draw,
            src_lib.then_some(PlayerMovementPositionHint::Top),
            dst_hint,
        ),
        ZoneReason::CastAnnouncement => (
            PlayerMovementCategory::Stack,
            PlayerMovementReason::CastAnnounce,
            src_lib.then_some(PlayerMovementPositionHint::Top),
            dst_hint,
        ),
        ZoneReason::PermanentResolution => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::ResolvePermanent,
            None,
            dst_hint,
        ),
        ZoneReason::ResolutionExit | ZoneReason::AllTargetsIllegalExit => (
            PlayerMovementCategory::Stack,
            PlayerMovementReason::ResolveSpell,
            None,
            dst_hint,
        ),
        ZoneReason::Countered => (
            PlayerMovementCategory::Stack,
            PlayerMovementReason::Counter,
            None,
            dst_hint,
        ),
        ZoneReason::Discard { .. }
        | ZoneReason::CycleDiscard { .. }
        | ZoneReason::TransmuteDiscard { .. }
        | ZoneReason::MadnessDeclined => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Discard,
            None,
            dst_hint,
        ),
        ZoneReason::PutLibraryCohortIntoGraveyard
        | ZoneReason::RevealedToGraveyard
        | ZoneReason::Mill { .. }
        | ZoneReason::Surveil { .. } => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Mill,
            src_lib.then_some(PlayerMovementPositionHint::Top),
            dst_hint,
        ),
        ZoneReason::Destroyed => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Destroy,
            None,
            dst_hint,
        ),
        ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Sacrifice,
            None,
            dst_hint,
        ),
        ZoneReason::ExiledByEffect
        | ZoneReason::Champion { .. }
        | ZoneReason::ExileCost
        | ZoneReason::UnearthExile
        | ZoneReason::WarpExile
        | ZoneReason::SearchToExile
        | ZoneReason::PlayerDeparture
        | ZoneReason::CascadeExile
        | ZoneReason::Ingest { .. }
        | ZoneReason::Plot
        | ZoneReason::Foretell
        | ZoneReason::Suspend
        | ZoneReason::DelveCost
        | ZoneReason::EscapeCost
        | ZoneReason::AlternativeHandExileCost => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Exile,
            src_lib.then_some(PlayerMovementPositionHint::Unknown),
            dst_hint,
        ),
        ZoneReason::ReturnToOwnersHand | ZoneReason::DashReturn | ZoneReason::Companion => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::ReturnToHand,
            None,
            dst_hint,
        ),
        ZoneReason::ReturnFromGraveyardToBattlefield
        | ZoneReason::UnearthReturn
        | ZoneReason::PersistReturn
        | ZoneReason::UndyingReturn => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Reanimate,
            None,
            dst_hint,
        ),
        ZoneReason::SearchToHand
        | ZoneReason::SearchToGraveyard
        | ZoneReason::SearchToBattlefield => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::Search,
            src_lib.then_some(PlayerMovementPositionHint::Unknown),
            dst_hint,
        ),
        ZoneReason::PutIntoOwnersLibrary(LibraryPlacement::Top) => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::PutTop,
            None,
            Some(PlayerMovementPositionHint::Top),
        ),
        ZoneReason::PutIntoOwnersLibrary(
            LibraryPlacement::Bottom | LibraryPlacement::BottomRandom,
        )
        | ZoneReason::ExiledCardsToLibraryBottom
        | ZoneReason::CascadeBottom
        | ZoneReason::Opening(OpeningMovePhase::ChargedBottom) => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::PutBottom,
            None,
            Some(PlayerMovementPositionHint::Bottom),
        ),
        ZoneReason::StateBased(reasons) => {
            let mapped = if reasons.contains(StateBasedMoveReason::LethalDestruction)
                || reasons.contains(StateBasedMoveReason::DeathtouchDestruction)
            {
                PlayerMovementReason::Destroy
            } else if reasons.contains(StateBasedMoveReason::CompletedSaga) {
                PlayerMovementReason::Sacrifice
            } else {
                PlayerMovementReason::ZoneChange
            };
            (PlayerMovementCategory::Zone, mapped, None, dst_hint)
        }
        ZoneReason::Conjure => (
            PlayerMovementCategory::Creation,
            PlayerMovementReason::TokenCreated,
            None,
            dst_hint,
        ),
        ZoneReason::Opening(_)
        | ZoneReason::CommanderReturn
        | ZoneReason::LandPlay
        | ZoneReason::ShuffleGraveyardIntoLibrary
        | ZoneReason::ShuffleHandAndGraveyardIntoLibrary
        | ZoneReason::ShufflePermanentIntoLibrary
        | ZoneReason::PutIntoOwnersLibrary(_)
        | ZoneReason::LookTopToHand
        | ZoneReason::LookTopToBattlefield
        | ZoneReason::HandToBattlefield
        | ZoneReason::ExileToBattlefield
        | ZoneReason::Manifest
        | ZoneReason::ReturnFromSacrifice
        | ZoneReason::ReturnFromLinkedExile
        | ZoneReason::TransfigureEntry
        | ZoneReason::NinjutsuEntry
        | ZoneReason::MechanismUnit => (
            PlayerMovementCategory::Zone,
            PlayerMovementReason::ZoneChange,
            src_lib.then_some(PlayerMovementPositionHint::Top),
            dst_hint,
        ),
    }
}

/// Bounded in-process movement continuity tracker shared across SSE, command-view,
/// view, reconnect, and spectator delivery paths.
///
/// Retains the most recent accepted transition steps per `(game_id, context_id)`
/// and each viewer's last-delivered `ViewerHandleSnapshot` so consecutive forward
/// updates project exact `before -> after` handle transitions even across handle
/// rotations and multi-step bot/opponent batches.
type MovementStepKey = (Uuid, Uuid, u64);
type ViewerHandleKey = (Uuid, Uuid, Uuid, Uuid, u8);

pub(crate) struct MovementContinuityTracker {
    steps: std::sync::Mutex<
        lru::LruCache<MovementStepKey, std::collections::VecDeque<RetainedMovementStep>>,
    >,
    viewer_handles: std::sync::Mutex<
        lru::LruCache<ViewerHandleKey, std::collections::VecDeque<ViewerHandleSnapshot>>,
    >,
}

const MAX_TRACKED_GAMES: usize = 128;
const MAX_TRACKED_VIEWERS: usize = 512;
const MAX_STEPS_PER_GAME: usize = 64;
const MAX_HISTORY_PER_VIEWER: usize = 4;

impl MovementContinuityTracker {
    pub(crate) fn new() -> Self {
        Self {
            steps: std::sync::Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(MAX_TRACKED_GAMES).expect("non-zero"),
            )),
            viewer_handles: std::sync::Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(MAX_TRACKED_VIEWERS).expect("non-zero"),
            )),
        }
    }

    fn viewer_key(after: &ViewerHandleSnapshot) -> (Uuid, Uuid, Uuid, Uuid, u8) {
        let mode_tag = match (after.disclosure, after.spectator) {
            (NativeDisclosure::CompletedParticipant, _) => 3u8,
            (NativeDisclosure::LiveParticipant, Some(true)) => 2u8,
            (NativeDisclosure::LiveParticipant, Some(false)) => 1u8,
            (NativeDisclosure::LiveParticipant, None) => 0u8,
        };
        (
            after.basis.game_id,
            after.basis.context_id,
            after.viewer_principal_id,
            after.viewer_seat_id,
            mode_tag,
        )
    }

    /// Evict retained movement steps and viewer baselines for a completed or evicted game.
    pub(crate) fn evict_game(&self, game_id: Uuid) {
        if let Ok(mut guard) = self.steps.lock() {
            let keys: Vec<MovementStepKey> = guard
                .iter()
                .filter_map(|(k, _)| (k.0 == game_id).then_some(*k))
                .collect();
            for key in keys {
                guard.pop(&key);
            }
        }
        if let Ok(mut guard) = self.viewer_handles.lock() {
            let keys: Vec<ViewerHandleKey> = guard
                .iter()
                .filter_map(|(k, _)| (k.0 == game_id).then_some(*k))
                .collect();
            for key in keys {
                guard.pop(&key);
            }
        }
    }

    /// Evict all retained movement steps and viewer baselines under memory pressure.
    pub(crate) fn clear(&self) {
        if let Ok(mut guard) = self.steps.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.viewer_handles.lock() {
            guard.clear();
        }
    }

    /// Record one authoritative engine step `(from_seq -> to_seq)` scoped by epoch.
    pub(crate) fn record_step(&self, game_id: Uuid, context_id: Uuid, step: RetainedMovementStep) {
        let epoch = step.after.state().basis().epoch;
        if let Ok(mut guard) = self.steps.lock() {
            let queue = guard.get_or_insert_mut((game_id, context_id, epoch), || {
                std::collections::VecDeque::with_capacity(32)
            });
            if queue
                .back()
                .is_some_and(|last| last.event_sequence == step.event_sequence)
            {
                return;
            }
            if queue.len() >= MAX_STEPS_PER_GAME {
                queue.pop_front();
            }
            queue.push_back(step);
        }
    }

    /// Commit an authorized viewer's delivered `ViewerHandleSnapshot` into the
    /// bounded per-viewer ring buffer (strictly after post-refresh authorization).
    ///
    /// Preserves recent prior sequences (up to `MAX_HISTORY_PER_VIEWER`) so
    /// concurrent `command-view` and SSE deliveries for cut `N` both see `N-1`,
    /// and never allows an older out-of-order read to clobber a newer baseline.
    pub(crate) fn commit_viewer_handles(&self, after: ViewerHandleSnapshot) {
        let key = Self::viewer_key(&after);
        if let Ok(mut guard) = self.viewer_handles.lock() {
            let history = guard.get_or_insert_mut(key, || {
                std::collections::VecDeque::with_capacity(MAX_HISTORY_PER_VIEWER)
            });
            if history
                .back()
                .is_some_and(|existing| !existing.compatible_scope(&after))
            {
                history.clear();
            }
            if let Some(slot) = history
                .iter_mut()
                .find(|existing| existing.through_event_sequence == after.through_event_sequence)
            {
                *slot = after;
                return;
            }
            // Only insert newer or in-window entries; keep ordered by sequence.
            if history
                .back()
                .is_some_and(|newest| after.through_event_sequence < newest.through_event_sequence)
            {
                return;
            }
            if history.len() >= MAX_HISTORY_PER_VIEWER {
                history.pop_front();
            }
            history.push_back(after);
        }
    }

    /// Project a viewer-safe `PlayerMovementBatch` WITHOUT mutating `viewer_handles`.
    /// Call `commit_viewer_handles` only after post-refresh authorization succeeds.
    pub(crate) fn project_for_delivery(
        &self,
        roster: &[NativeSeatBinding],
        after: &ViewerHandleSnapshot,
        allow_forward: bool,
        fallback_mode: PlayerMovementContinuityMode,
    ) -> PlayerMovementBatch {
        self.project_for_delivery_with_steps(roster, after, allow_forward, fallback_mode, &[])
    }

    /// Project a viewer-safe `PlayerMovementBatch` using optional caller-supplied
    /// observed steps (e.g. delayed spectator walks) without mutating the live tip queue.
    pub(crate) fn project_for_delivery_with_steps(
        &self,
        roster: &[NativeSeatBinding],
        after: &ViewerHandleSnapshot,
        allow_forward: bool,
        fallback_mode: PlayerMovementContinuityMode,
        extra_steps: &[RetainedMovementStep],
    ) -> PlayerMovementBatch {
        if !allow_forward {
            return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
        }

        let key = Self::viewer_key(after);
        let prefer_equal_seq = after.spectator.is_some();
        let previous = if let Ok(mut guard) = self.viewer_handles.lock() {
            guard.get(&key).and_then(|history| {
                if prefer_equal_seq {
                    // Sequential spectator polls issue fresh opaque handles at the same
                    // sequence; prefer the already-delivered same-sequence baseline so
                    // stationary `N -> N` handle continuity links against the live client
                    // handles instead of already-retired `N-1` handles.
                    history
                        .iter()
                        .rev()
                        .find(|p| {
                            p.compatible_predecessor_of(after)
                                && p.through_event_sequence == after.through_event_sequence
                        })
                        .or_else(|| {
                            history
                                .iter()
                                .rev()
                                .find(|p| p.compatible_predecessor_of(after))
                        })
                        .cloned()
                } else {
                    // Prefer the newest strictly-earlier compatible baseline `< N`
                    // so concurrent SSE & command-view deliveries for cut `N` both
                    // project the exact `(N-1 -> N)` transitions.
                    history
                        .iter()
                        .rev()
                        .find(|p| {
                            p.compatible_predecessor_of(after)
                                && p.through_event_sequence < after.through_event_sequence
                        })
                        .or_else(|| {
                            history
                                .iter()
                                .rev()
                                .find(|p| p.compatible_predecessor_of(after))
                        })
                        .cloned()
                }
            })
        } else {
            None
        };

        let Some(prev) = previous
            .as_ref()
            .filter(|p| p.compatible_predecessor_of(after))
        else {
            return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
        };

        let retained_steps: Vec<RetainedMovementStep> = if !extra_steps.is_empty() {
            extra_steps
                .iter()
                .filter(|s| {
                    s.event_sequence > prev.through_event_sequence
                        && s.event_sequence <= after.through_event_sequence
                })
                .cloned()
                .collect()
        } else if let Ok(mut guard) = self.steps.lock() {
            guard
                .get(&(
                    after.basis.game_id,
                    after.basis.context_id,
                    after.basis.epoch.get(),
                ))
                .map(|queue| {
                    queue
                        .iter()
                        .filter(|s| {
                            s.event_sequence > prev.through_event_sequence
                                && s.event_sequence <= after.through_event_sequence
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        if prev.through_event_sequence < after.through_event_sequence {
            let mut expected_from = prev.through_event_sequence.clone();
            let contiguous = !retained_steps.is_empty()
                && retained_steps.iter().all(|step| {
                    let ok = step.from_event_sequence == expected_from
                        && step.event_sequence > step.from_event_sequence;
                    expected_from = step.event_sequence.clone();
                    ok
                })
                && expected_from == after.through_event_sequence;
            if !contiguous {
                return reset_movement_batch(after.through_event_sequence.clone(), fallback_mode);
            }
        }

        let borrowed_steps: Vec<MovementTransitionStep<'_>> = retained_steps
            .iter()
            .map(|s| MovementTransitionStep {
                event_sequence: s.event_sequence.clone(),
                before: s.before.state(),
                journal: s.after.rules_journal(),
                after: s.after.state(),
            })
            .collect();

        project_movement_batch(roster, Some(prev), after, &borrowed_steps, fallback_mode)
    }

    /// Project a viewer-safe `PlayerMovementBatch` and commit `after` atomically
    /// (for already-authorized RAM paths and unit tests).
    pub(crate) fn attach_for_delivery(
        &self,
        roster: &[NativeSeatBinding],
        after: ViewerHandleSnapshot,
        allow_forward: bool,
        fallback_mode: PlayerMovementContinuityMode,
    ) -> PlayerMovementBatch {
        let batch = self.project_for_delivery(roster, &after, allow_forward, fallback_mode);
        self.commit_viewer_handles(after);
        batch
    }
}
