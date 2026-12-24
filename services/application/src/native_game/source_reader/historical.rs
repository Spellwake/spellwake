//! Accepted historical cut projections, separate from current command authority.
use super::replay_archive::{MAX_CUTS_PER_PAGE, StagedArchivePage};
use super::rpc::RecordBudget;
use super::*;
use crate::player_wire::{PlayerMovementBatch, PlayerMovementContinuityMode, PlayerTerminal};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel, sync_channel},
    },
    thread,
};

/// One verified SQL-winning historical observation. No mutable projection or
/// private command registry escapes the walk. This is not HTTP delivery authority.
pub struct NativeHistoricalObservation {
    pub(super) receipt_id: Uuid,
    pub(super) checkpoint_id: Uuid,
    pub(super) creator_receipt_id: Uuid,
    pub(super) view_ref: NativeArtifactRef,
    pub(super) event_id: Uuid,
    pub(super) event_ref: NativeArtifactRef,
    pub(super) state_ref: NativeArtifactRef,
    pub(super) projection: NativeProjectedSnapshot,
    pub(super) terminal: Option<PlayerTerminal>,
    pub(super) forward_movements: Option<PlayerMovementBatch>,
}
impl NativeHistoricalObservation {
    /// Original SQL View receipt, for private archive/cursor composition only.
    pub fn receipt_id(&self) -> Uuid {
        self.receipt_id
    }
    /// Accepted SQL checkpoint identity, not a private artifact locator.
    pub fn checkpoint_id(&self) -> Uuid {
        self.checkpoint_id
    }
    /// Canonical accepted creator source independently selected by SQL.
    pub fn creator_receipt_id(&self) -> Uuid {
        self.creator_receipt_id
    }
    /// Private SQL-winning View artifact for retained lineage, never a client URL.
    pub fn view_reference(&self) -> &NativeArtifactRef {
        &self.view_ref
    }
    /// Actual verified projection and its independent small metadata.
    pub fn projection(&self) -> &NativeProjectedSnapshot {
        &self.projection
    }
    /// Native conclusion bound to this cut's seats; None before the game ends.
    /// Operational no-contest is never inferred here.
    pub fn terminal(&self) -> Option<&PlayerTerminal> {
        self.terminal.as_ref()
    }
    /// Viewer-safe single-step forward movement batch from `sequence - 1 -> sequence`.
    pub fn forward_movements(&self) -> Option<&PlayerMovementBatch> {
        self.forward_movements.as_ref()
    }
}
/// Complete original native walk and historical observations. Current actor and
/// source renewal are still required before any public publication. A failed walk
/// returns no collection, even if private immutable Views were issued along it.
pub struct NativeHumanHistory {
    recovered: RecoveredNativeGame,
    observations: Vec<NativeHistoricalObservation>,
    remaining_budget: NativeRecoveryBudget,
    disclosure: NativeDisclosure,
}
impl NativeHumanHistory {
    /// Disclosure established by this producer, never selected by a cursor body.
    pub fn disclosure(&self) -> NativeDisclosure {
        self.disclosure
    }
    /// Actual final accepted cut, not a command lease or completed-reveal permit.
    pub fn recovered(&self) -> &RecoveredNativeGame {
        &self.recovered
    }
    /// Complete ordered seat-filtered cut observations, including baseline zero.
    pub fn observations(&self) -> &[NativeHistoricalObservation] {
        &self.observations
    }
    /// Unused aggregate budget left after this walk, for further page/archive work.
    pub(super) fn remaining_budget(&self) -> NativeRecoveryBudget {
        self.remaining_budget.clone()
    }
}

/// Borrowed accepted cut. Construction occurs only after HistoryReplay observed
/// the actual checkpoint and verified its retained native Event/result bytes.
pub(in crate::native_game) struct HistoricalCut<'a> {
    checkpoint: &'a NativeCheckpoint,
    binding: NativeBinding,
    opening_receipt_id: Uuid,
    checkpoint_id: Uuid,
    creator_receipt_id: Uuid,
    through: Amount,
    event_id: Uuid,
    event_ref: NativeArtifactRef,
    source_anchor: NativeArtifactRef,
    full: bool,
}
/// Verified cut metadata and an owned reference to its immutable native state.
struct ArchiveViewJob {
    perspective: usize,
    cut_index: usize,
    checkpoint: Arc<NativeCheckpoint>,
    binding: NativeBinding,
    opening_receipt_id: Uuid,
    checkpoint_id: Uuid,
    creator_receipt_id: Uuid,
    through: Amount,
    event_id: Uuid,
    event_ref: NativeArtifactRef,
    source_anchor: NativeArtifactRef,
    full: bool,
}

impl ArchiveViewJob {
    fn new(
        perspective: usize,
        cut_index: usize,
        checkpoint: Arc<NativeCheckpoint>,
        cut: HistoricalCut<'_>,
    ) -> Self {
        Self {
            perspective,
            cut_index,
            checkpoint,
            binding: cut.binding,
            opening_receipt_id: cut.opening_receipt_id,
            checkpoint_id: cut.checkpoint_id,
            creator_receipt_id: cut.creator_receipt_id,
            through: cut.through,
            event_id: cut.event_id,
            event_ref: cut.event_ref,
            source_anchor: cut.source_anchor,
            full: cut.full,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render(
        self,
        repository: &NativeSourceRepository,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        proof: Option<&HistoricalCompletionAuthority>,
        budget: RecordBudget<'_>,
        archive: bool,
        cache: Option<(&super::view::VerifiedViewCache, &str)>,
    ) -> Result<RenderedObservation, NativeSourceError> {
        let provenance = self.checkpoint.provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(programs, provenance)
            .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
        let cut = HistoricalCut {
            checkpoint: &self.checkpoint,
            binding: self.binding,
            opening_receipt_id: self.opening_receipt_id,
            checkpoint_id: self.checkpoint_id,
            creator_receipt_id: self.creator_receipt_id,
            through: self.through,
            event_id: self.event_id,
            event_ref: self.event_ref,
            source_anchor: self.source_anchor,
            full: self.full,
        };
        repository.project_verified_cut(store, cut, &display, proof, budget, archive, cache)
    }
}

struct RenderedObservation {
    observation: NativeHistoricalObservation,
    candidate: Arc<spellwake_engine::game::NativeCandidate>,
    handles: crate::native_game::movements::ViewerHandleSnapshot,
    roster: Vec<NativeSeatBinding>,
}

struct PreviousCutTransition {
    sequence: Amount,
    candidate: Arc<spellwake_engine::game::NativeCandidate>,
    handles: crate::native_game::movements::ViewerHandleSnapshot,
}

fn attach_forward_movements(
    previous: &mut Option<PreviousCutTransition>,
    mut rendered: RenderedObservation,
) -> NativeHistoricalObservation {
    let curr_seq = rendered
        .observation
        .projection
        .snapshot()
        .through_event_sequence
        .clone();
    if let Some(prev) = previous.as_ref()
        && prev.sequence.checked_add(&Amount::from(1)).ok().as_ref() == Some(&curr_seq)
        && prev.handles.compatible_predecessor_of(&rendered.handles)
    {
        let batch = crate::native_game::movements::project_movement_batch(
            &rendered.roster,
            Some(&prev.handles),
            &rendered.handles,
            &[crate::native_game::movements::MovementTransitionStep {
                event_sequence: curr_seq.clone(),
                before: prev.candidate.state(),
                journal: rendered.candidate.rules_journal(),
                after: rendered.candidate.state(),
            }],
            PlayerMovementContinuityMode::ReplaySeek,
        );
        if batch.continuity_mode == PlayerMovementContinuityMode::Forward {
            rendered.observation.forward_movements = Some(batch);
        }
    }
    *previous = Some(PreviousCutTransition {
        sequence: curr_seq,
        candidate: rendered.candidate,
        handles: rendered.handles,
    });
    rendered.observation
}

/// Which historical authority a walk runs under.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoricalKind {
    /// Native conclusion + SQL completion, full reveal.
    CompletedFull,
    /// Native conclusion + SQL completion, any retained seat filtered.
    #[cfg(test)]
    CompletedSeat,
    /// Accepted operational no-contest before any native conclusion, any
    /// retained seat filtered. Never full reveal.
    IncidentSeat,
}
/// Original terminal truth plus SQL participant completion permission, or an
/// accepted operational no-contest classification (seat-filtered only). Neither
/// serializable nor externally constructible, and never a session lifetime lease.
pub(in crate::native_game) struct HistoricalCompletionAuthority {
    access: NativeHumanAccess,
    initial_ref: NativeArtifactRef,
    terminal_ref: NativeArtifactRef,
    full_allowed: bool,
}

/// The verified terminal observation shared by one portable archive build.
pub(super) struct ArchiveCompletionAuthority {
    proof: HistoricalCompletionAuthority,
    pub(super) proof_records: usize,
    pub(super) proof_bytes: u64,
    pub(super) humans: Vec<Uuid>,
    pub(super) roster: Vec<Uuid>,
}

pub(super) struct ArchivePerspective {
    pub(super) seat: Uuid,
    pub(super) disclosure: NativeDisclosure,
    pub(super) observations: Vec<NativeHistoricalObservation>,
    pub(super) pages: Vec<StagedArchivePage>,
    pub(super) produced: usize,
    last_transition: Option<PreviousCutTransition>,
}

impl ArchivePerspective {
    fn new(seat: Uuid, disclosure: NativeDisclosure) -> Self {
        Self {
            seat,
            disclosure,
            observations: Vec::new(),
            pages: Vec::new(),
            produced: 0,
            last_transition: None,
        }
    }
}

type ArchiveItem<T> = ((usize, usize), T);
type ArchiveResult = ArchiveItem<Result<RenderedObservation, NativeSourceError>>;

fn ordered_archive_batch<T>(
    results: impl IntoIterator<Item = ArchiveItem<Result<T, NativeSourceError>>>,
    perspectives: usize,
) -> Result<Vec<ArchiveItem<T>>, NativeSourceError> {
    let limit = perspectives
        .checked_mul(MAX_CUTS_PER_PAGE)
        .ok_or_else(invalid)?;
    let mut rendered = Vec::new();
    for (index, result) in results {
        if index.0 >= perspectives || rendered.len() >= limit {
            return Err(invalid());
        }
        rendered.push((index, result?));
    }
    rendered.sort_unstable_by_key(|entry| entry.0);
    if rendered.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(invalid());
    }
    Ok(rendered)
}
type ArchiveBatch = (Sender<ArchiveResult>, Receiver<ArchiveResult>);

// Each job owns the only additional sender for its batch. Closing the
// producer endpoint lets a drain terminate even if a job failed or was
// skipped after an oversized disclosure. A missing reply is never success.
fn finish_archive_batch(
    batch: &mut ArchiveBatch,
    perspectives: &mut [ArchivePerspective],
    through: usize,
    oversized: &AtomicBool,
    mut staging: Option<&mut NativeRecoveryBudget>,
) -> Result<(), NativeSourceError> {
    let (sender, results) = std::mem::replace(batch, channel());
    drop(sender);
    let rendered = ordered_archive_batch(results, perspectives.len())?;
    let omit_full = oversized.load(Ordering::Acquire);
    for ((perspective, cut_index), rendered_cut) in rendered {
        let part = perspectives.get_mut(perspective).ok_or_else(invalid)?;
        if omit_full && part.disclosure == NativeDisclosure::CompletedParticipant {
            continue;
        }
        if cut_index != part.produced
            || rendered_cut
                .observation
                .projection
                .snapshot()
                .viewer_seat_id
                != part.seat
            || part.observations.len() >= MAX_CUTS_PER_PAGE
        {
            return Err(invalid());
        }
        let observation = attach_forward_movements(&mut part.last_transition, rendered_cut);
        part.produced += 1;
        part.observations.push(observation);
    }
    for part in perspectives {
        if omit_full && part.disclosure == NativeDisclosure::CompletedParticipant {
            part.observations.clear();
            part.pages.clear();
            continue;
        }
        if part.produced != through {
            return Err(invalid());
        }
        if let Some(budget) = staging.as_deref_mut() {
            part.stage_page(budget)?;
        }
    }
    Ok(())
}

pub(super) struct ArchiveHistory {
    pub(super) recovered: RecoveredNativeGame,
    pub(super) perspectives: Vec<ArchivePerspective>,
}

// A completed view includes every library. It can exceed the frame budget
// even though all participant views fit. Drop the entire optional disclosure
// in that case. Every seat-filtered cut must still pass all checks.
fn full_view_too_large(full: bool, error: &NativeSourceError) -> bool {
    full && matches!(error.0, Failure::View(NativeViewError::Size))
}

// Reserve the requesting participant's historical view. Full disclosure is
// optional and includes every hand and library. Charge all such views against
// the existing shared archive budget, regardless of which seat opened replay.
fn reserved_seat_view(requester: bool, full: bool) -> bool {
    requester && !full
}

#[test]
fn full_replay_batch_preserves_page_order_and_a_fixed_six_seat_window() {
    // Six live and six completed perspectives return in reverse order.
    let mut reconstructed = vec![Vec::new(); 12];
    let mut peak = 0;
    for start in (0..175).step_by(MAX_CUTS_PER_PAGE) {
        let jobs = (start..(start + MAX_CUTS_PER_PAGE).min(175))
            .rev()
            .flat_map(|cut| {
                (0..12)
                    .rev()
                    .map(move |seat| ((seat, cut), Ok(seat * 1000 + cut)))
            });
        let sorted = ordered_archive_batch(jobs, 12).unwrap();
        peak = peak.max(sorted.len());
        for ((seat, _), value) in sorted {
            reconstructed[seat].push(value);
        }
    }
    assert_eq!(peak, 12 * 64);
    for (seat, timeline) in reconstructed.iter().enumerate() {
        assert_eq!(
            *timeline,
            (0..175).map(|i| seat * 1000 + i).collect::<Vec<_>>()
        );
    }
    assert!(ordered_archive_batch((0..65).map(|i| ((0, i), Ok(i))), 1).is_err());
    assert!(ordered_archive_batch([((0, 0), Ok(1)), ((0, 0), Ok(2))], 1).is_err());
    assert!(ordered_archive_batch([((1, 0), Ok(1))], 1).is_err());
}

#[test]
fn full_replay_batch_cannot_skip_live_work_or_reclassify_a_storage_failure() {
    let mut batch: ArchiveBatch = channel();
    let oversized = AtomicBool::new(false);
    let mut parts = [ArchivePerspective::new(
        Uuid::from_u128(1),
        NativeDisclosure::LiveParticipant,
    )];
    assert!(finish_archive_batch(&mut batch, &mut parts, 1, &oversized, None).is_err());

    // An oversize optional disclosure can only drop completed perspectives.
    oversized.store(true, Ordering::Release);
    let mut full = [ArchivePerspective::new(
        Uuid::from_u128(1),
        NativeDisclosure::CompletedParticipant,
    )];
    finish_archive_batch(&mut batch, &mut full, 1, &oversized, None).unwrap();
    assert!(finish_archive_batch(&mut batch, &mut parts, 1, &oversized, None).is_err());

    let error = NativeSourceError(Failure::Checkpoint(NativeCheckpointError::Budget));
    assert!(batch.0.send(((0, 0), Err(error))).is_ok());
    assert!(matches!(
        finish_archive_batch(&mut batch, &mut full, 1, &oversized, None),
        Err(NativeSourceError(Failure::Checkpoint(
            NativeCheckpointError::Budget
        )))
    ));
}

#[test]
fn full_replay_reserves_only_the_requesters_private_view() {
    // A long six-seat game can exhaust one allowance for a single full
    // perspective even when all the views together fit the planned budget.
    let mut reserved = 0;
    let mut shared = 0;
    for seat in 0..6 {
        for full in [false, true] {
            let bytes = 51 * 2 * if full { 762_000 } else { 50_000 };
            if reserved_seat_view(seat == 3, full) {
                reserved += bytes;
            } else {
                shared += bytes;
            }
        }
    }
    assert_eq!(reserved, 51 * 2 * 50_000);
    assert_eq!(shared, 51 * 2 * (5 * 50_000 + 6 * 762_000));
    assert!(reserved < 64 * 1024 * 1024);
    assert!(shared < 11 * 64 * 1024 * 1024);
    assert!(!reserved_seat_view(false, false));
}

#[test]
fn only_oversized_full_disclosure_may_be_omitted() {
    let size = NativeSourceError(Failure::View(NativeViewError::Size));
    assert!(full_view_too_large(true, &size));
    assert!(!full_view_too_large(false, &size));
    assert!(!full_view_too_large(true, &invalid()));
    assert!(!full_view_too_large(
        true,
        &NativeSourceError(Failure::View(NativeViewError::Invalid))
    ));
}

impl ArchiveCompletionAuthority {
    pub(super) fn charge_recovery(
        &self,
        budget: &mut NativeRecoveryBudget,
        perspectives: usize,
    ) -> Result<(), NativeSourceError> {
        // Preserve the existing logical proof + recall charge per view, although
        // the native walks now serve the whole archive.
        let walks = perspectives.checked_mul(2).ok_or_else(invalid)?;
        let records = self.proof_records.checked_mul(walks).ok_or_else(invalid)?;
        let bytes = self
            .proof_bytes
            .checked_mul(u64::try_from(walks).map_err(|_| invalid())?)
            .ok_or_else(invalid)?;
        budget
            .charge_work(records, bytes)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))
    }
}
impl HistoricalCompletionAuthority {
    fn from_recovered(
        access: &NativeHumanAccess,
        recovered: &RecoveredNativeGame,
        kind: HistoricalKind,
    ) -> Result<Self, NativeSourceError> {
        let native_conclusion = recovered.checkpoint().state().outcome().is_some();
        let allowed = match kind {
            HistoricalKind::CompletedFull => {
                access.completed_disclosure().is_some() && native_conclusion
            }
            #[cfg(test)]
            HistoricalKind::CompletedSeat => {
                access.completed_disclosure().is_some() && native_conclusion
            }
            HistoricalKind::IncidentSeat => access.operational_no_contest() && !native_conclusion,
        };
        if !allowed
            || !access.matches_source(recovered)
            || !recovered.history_evidence().transitions_verified()
        {
            return Err(invalid());
        }
        Ok(Self {
            access: access.clone(),
            initial_ref: recovered.checkpoint().initial_reference().clone(),
            terminal_ref: recovered.checkpoint().reference().clone(),
            full_allowed: kind == HistoricalKind::CompletedFull,
        })
    }
    pub(in crate::native_game) fn permits(&self, cut: &HistoricalCut<'_>) -> bool {
        let basis = cut.checkpoint.basis();
        let terminal = self.access.basis();
        self.full_allowed
            && cut.full
            && cut.source_anchor == self.terminal_ref
            && cut.checkpoint.initial_reference() == &self.initial_ref
            && basis.game_id == terminal.game_id
            && basis.context_id == terminal.context_id
            && basis.epoch == terminal.epoch
            && basis.revision <= terminal.revision
            && &cut.through <= self.access.frontier()
    }
}
impl<'a> HistoricalCut<'a> {
    pub(in crate::native_game) fn projection_source(
        &self,
    ) -> (&'a GameState, &NativeBinding, &Amount) {
        (self.checkpoint.state(), &self.binding, &self.through)
    }
    fn from_verified_observation(
        access: &NativeHumanAccess,
        source: &NativeGameSource,
        opening: &NativeOpeningSource,
        group: &super::history::Group,
        checkpoint: &'a NativeCheckpoint,
        perspective: Uuid,
        completion: Option<(&HistoricalCompletionAuthority, bool)>,
    ) -> Result<Self, NativeSourceError> {
        let full = completion.is_some_and(|(_, full)| full);
        let completion = completion.map(|(authority, _)| authority);
        if full && completion.is_some_and(|authority| !authority.full_allowed) {
            return Err(invalid());
        }
        let [event] = group.events.as_slice() else {
            return Err(invalid());
        };
        let basis = checkpoint.basis();
        if let Some(completion) = completion {
            if !completion.access.same_delivery_source(access) {
                return Err(invalid());
            }
        } else if perspective != access.viewer_seat_id() {
            return Err(invalid());
        }
        if !access.matches_source_metadata(source, opening)
            || group.event_schema_revision.is_none()
            || group.accepted_revision != basis.revision
            || group.state_ref != *checkpoint.reference()
            || checkpoint.initial_reference() != opening.artifacts().initial()
            || basis.game_id != source.game_id()
            || basis.context_id != source.context_ids().0
            || basis.epoch != opening.native_epoch()
            || basis.revision > access.basis().revision
            || event.sequence > *source.last_event_sequence()
            || basis.revision.get() == 0
                && (group.checkpoint_id != opening.receipt_ids().2
                    || group.creator_receipt_id != opening.receipt_ids().1)
        {
            return Err(invalid());
        }
        let binding = checkpoint
            .binding(perspective)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        Ok(Self {
            checkpoint,
            binding,
            opening_receipt_id: opening.receipt_ids().0,
            checkpoint_id: group.checkpoint_id,
            creator_receipt_id: group.creator_receipt_id,
            through: event.sequence.clone(),
            event_id: event.event_id,
            event_ref: event.private_payload_ref.clone(),
            source_anchor: source.record.checkpoint.state_ref.clone(),
            full,
        })
    }
}
impl NativeSourceRepository {
    /// Verify the accepted terminal history once for the archive's perspectives.
    pub(super) fn archive_completion_authority(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        mut budget: NativeRecoveryBudget,
    ) -> Result<Option<ArchiveCompletionAuthority>, NativeSourceError> {
        let kind = if access.completed_disclosure().is_some() {
            HistoricalKind::CompletedFull
        } else if access.operational_no_contest() {
            HistoricalKind::IncidentSeat
        } else {
            return Err(invalid());
        };
        let (initial_records, initial_bytes) = budget.remaining();
        let Some(recovered) = self.recover_observed(
            access.basis().game_id,
            store,
            programs,
            &mut budget,
            &mut |_, _, _, _, _| Ok(()),
        )?
        else {
            return Ok(None);
        };
        let proof = HistoricalCompletionAuthority::from_recovered(access, &recovered, kind)?;
        let binding = recovered
            .checkpoint()
            .binding(access.viewer_seat_id())
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let (remaining_records, remaining_bytes) = budget.remaining();
        Ok(Some(ArchiveCompletionAuthority {
            humans: recovered.source().human_seats().collect(),
            roster: binding.seats.iter().map(|seat| seat.seat_id).collect(),
            proof,
            proof_records: initial_records
                .checked_sub(remaining_records)
                .ok_or_else(invalid)?,
            proof_bytes: initial_bytes
                .checked_sub(remaining_bytes)
                .ok_or_else(invalid)?,
        }))
    }

    /// Project all archive perspectives from one observed, verified native walk.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_archive_history(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        authority: &ArchiveCompletionAuthority,
        mut native_budget: NativeRecoveryBudget,
        first_budget: &Mutex<NativeRecoveryBudget>,
        shared_budget: &Mutex<NativeRecoveryBudget>,
        mut staging: NativeRecoveryBudget,
        cache: Option<(&super::view::VerifiedViewCache, &str)>,
    ) -> Result<Option<ArchiveHistory>, NativeSourceError> {
        let proof = &authority.proof;
        let viewer = proof.access.viewer_seat_id();
        let mut perspectives: Vec<_> = authority
            .humans
            .iter()
            .map(|&seat| ArchivePerspective::new(seat, NativeDisclosure::LiveParticipant))
            .collect();
        if proof.full_allowed {
            perspectives.extend(authority.roster.iter().map(|&seat| {
                ArchivePerspective::new(seat, NativeDisclosure::CompletedParticipant)
            }));
        }
        let physical_start = native_budget.remaining();
        let failed = AtomicBool::new(false);
        let oversized = AtomicBool::new(false);
        let mut cut_count = 0usize;
        let recovered = thread::scope(|scope| {
            // One cut can wait in the queue. At most six extra jobs are active,
            // and each job shares the verified native State for its cut.
            let (send, receive) =
                sync_channel::<(ArchiveViewJob, Sender<ArchiveResult>)>(perspectives.len());
            let queue = Arc::new(Mutex::new(receive));
            let mut batch: ArchiveBatch = channel();
            let mut workers = Vec::new();
            for _ in 0..perspectives.len().min(6) {
                let queue = Arc::clone(&queue);
                let failed = &failed;
                let oversized = &oversized;
                let worker = thread::Builder::new()
                    .stack_size(16 * 1024 * 1024)
                    .spawn_scoped(scope, move || {
                        loop {
                            let task = queue.lock().map_err(|_| invalid())?.recv();
                            let Ok((job, output)) = task else { break };
                            let full = job.full;
                            if failed.load(Ordering::Relaxed)
                                || (full && oversized.load(Ordering::Relaxed))
                            {
                                continue;
                            }
                            let first = reserved_seat_view(job.binding.viewer == viewer, job.full);
                            let budget = if first { first_budget } else { shared_budget };
                            let index = (job.perspective, job.cut_index);
                            let result = job.render(
                                self,
                                store,
                                programs,
                                Some(proof),
                                RecordBudget::Shared(budget),
                                true,
                                cache,
                            );
                            if let Err(error) = &result {
                                if full_view_too_large(full, error) {
                                    oversized.store(true, Ordering::Release);
                                    continue;
                                }
                                failed.store(true, Ordering::Relaxed);
                            }
                            if output.send((index, result)).is_err() {
                                // The collector has already refused this batch.
                                break;
                            }
                        }
                        Ok::<(), NativeSourceError>(())
                    })
                    .map_err(|error| {
                        NativeSourceError(Failure::Backend(BackendError::caused(
                            "replay view worker",
                            error,
                        )))
                    })?;
                workers.push(worker);
            }
            drop(queue);
            let recovered = self.recover_observed(
                proof.access.basis().game_id,
                store,
                programs,
                &mut native_budget,
                &mut |source, opening, group, checkpoint, _| {
                    if failed.load(Ordering::Relaxed) {
                        return Err(invalid());
                    }
                    // Keep the final batch for the original tip checks. Pack
                    // complete earlier pages before queuing another cut.
                    if cut_count != 0 && cut_count.is_multiple_of(MAX_CUTS_PER_PAGE) {
                        finish_archive_batch(
                            &mut batch,
                            &mut perspectives,
                            cut_count,
                            &oversized,
                            Some(&mut staging),
                        )?;
                    }
                    let shared = Arc::new(checkpoint.clone());
                    for (index, perspective) in perspectives.iter().enumerate() {
                        let full = perspective.disclosure == NativeDisclosure::CompletedParticipant;
                        let cut = HistoricalCut::from_verified_observation(
                            &proof.access,
                            source,
                            opening,
                            group,
                            checkpoint,
                            perspective.seat,
                            Some((proof, full)),
                        )?;
                        send.send((
                            ArchiveViewJob::new(index, cut_count, Arc::clone(&shared), cut),
                            batch.0.clone(),
                        ))
                        .map_err(|_| invalid())?;
                    }
                    cut_count += 1;
                    Ok(())
                },
            );
            drop(send);
            let mut worker_failure = None;
            for worker in workers {
                if let Err(error) = worker
                    .join()
                    .map_err(|_| invalid())
                    .and_then(|result| result)
                {
                    worker_failure.get_or_insert(error);
                }
            }
            if let Some(error) = worker_failure {
                return Err(error);
            }
            if recovered.is_err() {
                // Surface the specific worker failure before the generic
                // cancellation observed by the native producer.
                drop(batch.0);
                for (_, result) in batch.1 {
                    result?;
                }
            } else {
                finish_archive_batch(&mut batch, &mut perspectives, cut_count, &oversized, None)?;
            }
            recovered
        })?;
        if oversized.into_inner() {
            perspectives.truncate(authority.humans.len());
        }
        let Some(recovered) = recovered else {
            return Ok(None);
        };
        let physical_end = native_budget.remaining();
        if !proof.access.matches_source(&recovered)
            || !recovered.history_evidence().transitions_verified()
            || physical_start.0.checked_sub(physical_end.0) != Some(authority.proof_records)
            || physical_start.1.checked_sub(physical_end.1) != Some(authority.proof_bytes)
        {
            return Err(invalid());
        }
        Ok(Some(ArchiveHistory {
            recovered,
            perspectives,
        }))
    }

    /// Project the actual admitted human's historical seat over one native walk.
    /// SQL first-winner View issuance determines all public handles. No historical
    /// projection becomes an IssuedNativeHumanView/current command operand.
    ///
    /// Caller must refresh the original actor/session/account and complete source
    /// after composition and retain its deadline through actual HTTP publication.
    /// This ordinary seat-filtered producer does not authorize completed-full
    /// history; that path requires its separate terminal authority.
    ///
    /// # Errors
    /// Rejects stale access/root/cut, missing selected-card provenance, unqualified
    /// legacy/multi-Event history, native byte disagreement, View/registry faults
    /// or aggregate budget exhaustion. None means the selected game disappeared.
    pub fn project_human_history(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        budget: NativeRecoveryBudget,
    ) -> Result<Option<NativeHumanHistory>, NativeSourceError> {
        self.project_human_history_cached(store, programs, access, budget, None)
    }

    pub(super) fn project_human_history_cached(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        budget: NativeRecoveryBudget,
        cache: Option<(&super::view::VerifiedViewCache, &str)>,
    ) -> Result<Option<NativeHumanHistory>, NativeSourceError> {
        self.collect_human_history(
            store,
            programs,
            access,
            budget,
            access.viewer_seat_id(),
            None,
            cache,
        )
    }
    /// Project any retained perspective after actual native and SQL completion.
    /// Earlier cuts use a sealed read-only permit; no terminal State is fabricated.
    /// Fresh original actor/source/deadline checks are still required for delivery.
    /// # Errors
    /// Rejects premature/operational-only completion, foreign perspectives, original
    /// source drift and every strict history/View/budget failure. No partial output.
    pub fn project_completed_history(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        perspective: Uuid,
        budget: NativeRecoveryBudget,
    ) -> Result<Option<NativeHumanHistory>, NativeSourceError> {
        self.project_authorized_history(
            store,
            programs,
            access,
            perspective,
            budget,
            HistoricalKind::CompletedFull,
        )
    }
    /// Seat-filtered history of any retained seat, only after the same actual
    /// native terminal and SQL completion authority as full reveal. A completed
    /// participant may already see every seat in full, so this discloses nothing
    /// further; it exists so one retained archive can serve each seat's own
    /// historical replay. Live games never reach this path.
    /// # Errors
    /// As project_completed_history.
    #[cfg(test)]
    pub(in crate::native_game) fn project_retained_seat_history(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        perspective: Uuid,
        budget: NativeRecoveryBudget,
    ) -> Result<Option<NativeHumanHistory>, NativeSourceError> {
        self.project_authorized_history(
            store,
            programs,
            access,
            perspective,
            budget,
            HistoricalKind::CompletedSeat,
        )
    }
    fn project_authorized_history(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        perspective: Uuid,
        mut budget: NativeRecoveryBudget,
        kind: HistoricalKind,
    ) -> Result<Option<NativeHumanHistory>, NativeSourceError> {
        let precondition = match kind {
            HistoricalKind::IncidentSeat => access.operational_no_contest(),
            _ => access.completed_disclosure().is_some(),
        };
        if !precondition {
            return Err(invalid());
        }
        let recovered = self.recover_observed(
            access.basis().game_id,
            store,
            programs,
            &mut budget,
            &mut |_, _, _, _, _| Ok(()),
        )?;
        let Some(recovered) = recovered else {
            return Ok(None);
        };
        let authority = HistoricalCompletionAuthority::from_recovered(access, &recovered, kind)?;
        recovered
            .checkpoint()
            .binding(perspective)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        // Preserve only original terminal evidence metadata; the second original
        // walk owns its own actual State, not a cloned first-pass State.
        drop(recovered);
        self.collect_human_history(
            store,
            programs,
            access,
            budget,
            perspective,
            Some((&authority, kind == HistoricalKind::CompletedFull)),
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn collect_human_history(
        &self,
        store: &NativeArtifactStore,
        programs: &NativeProgramSource,
        access: &NativeHumanAccess,
        mut budget: NativeRecoveryBudget,
        perspective: Uuid,
        completion: Option<(&HistoricalCompletionAuthority, bool)>,
        cache: Option<(&super::view::VerifiedViewCache, &str)>,
    ) -> Result<Option<NativeHumanHistory>, NativeSourceError> {
        let full = completion.is_some_and(|(_, full)| full);
        let disclosure = if full {
            NativeDisclosure::CompletedParticipant
        } else {
            NativeDisclosure::LiveParticipant
        };
        if cache.is_some() && completion.is_none() {
            let worker_start = budget.remaining();
            let worker_budget = Mutex::new(budget.clone());
            let failed = AtomicBool::new(false);
            let mut cut_count = 0usize;
            let (recovered, rendered) = thread::scope(|scope| {
                let (send, receive) = sync_channel::<ArchiveViewJob>(12);
                let queue = Arc::new(Mutex::new(receive));
                let (output, results) = channel();
                let mut workers = Vec::new();
                for _ in 0..6 {
                    let queue = Arc::clone(&queue);
                    let output = output.clone();
                    let failed = &failed;
                    let worker_budget = &worker_budget;
                    let worker = thread::Builder::new()
                        .stack_size(16 * 1024 * 1024)
                        .spawn_scoped(scope, move || {
                            loop {
                                let task = queue.lock().map_err(|_| invalid())?.recv();
                                let Ok(job) = task else { break };
                                if failed.load(Ordering::Relaxed) {
                                    continue;
                                }
                                let cut_index = job.cut_index;
                                let result = job.render(
                                    self,
                                    store,
                                    programs,
                                    None,
                                    RecordBudget::Shared(worker_budget),
                                    false,
                                    cache,
                                );
                                if result.is_err() {
                                    failed.store(true, Ordering::Relaxed);
                                }
                                output.send((cut_index, result)).map_err(|_| invalid())?;
                            }
                            Ok::<(), NativeSourceError>(())
                        })
                        .map_err(|error| {
                            NativeSourceError(Failure::Backend(BackendError::caused(
                                "history view worker",
                                error,
                            )))
                        })?;
                    workers.push(worker);
                }
                drop(queue);
                drop(output);
                let recovered = self.recover_observed(
                    access.basis().game_id,
                    store,
                    programs,
                    &mut budget,
                    &mut |source, opening, group, checkpoint, _| {
                        if failed.load(Ordering::Relaxed) {
                            return Err(invalid());
                        }
                        let cut = HistoricalCut::from_verified_observation(
                            access,
                            source,
                            opening,
                            group,
                            checkpoint,
                            perspective,
                            None,
                        )?;
                        send.send(ArchiveViewJob::new(
                            0,
                            cut_count,
                            Arc::new(checkpoint.clone()),
                            cut,
                        ))
                        .map_err(|_| invalid())?;
                        cut_count += 1;
                        Ok(())
                    },
                );
                drop(send);
                let mut worker_failure = None;
                for worker in workers {
                    if let Err(error) = worker
                        .join()
                        .map_err(|_| invalid())
                        .and_then(|result| result)
                    {
                        worker_failure.get_or_insert(error);
                    }
                }
                let mut rendered = Vec::new();
                for (cut_index, result) in results {
                    rendered.push((cut_index, result?));
                }
                if let Some(error) = worker_failure {
                    return Err(error);
                }
                Ok::<_, NativeSourceError>((recovered?, rendered))
            })?;
            let worker_end = worker_budget
                .into_inner()
                .map_err(|_| invalid())?
                .remaining();
            let used_records = worker_start
                .0
                .checked_sub(worker_end.0)
                .ok_or_else(invalid)?;
            let used_bytes = worker_start
                .1
                .checked_sub(worker_end.1)
                .ok_or_else(invalid)?;
            budget
                .charge_work(used_records, used_bytes)
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            let Some(recovered) = recovered else {
                return Ok(None);
            };
            let mut rendered = rendered;
            rendered.sort_unstable_by_key(|entry| entry.0);
            let mut observations = Vec::with_capacity(cut_count);
            let mut previous_transition = None;
            for (cut_index, rendered_cut) in rendered {
                if cut_index != observations.len() {
                    return Err(invalid());
                }
                observations.push(attach_forward_movements(
                    &mut previous_transition,
                    rendered_cut,
                ));
            }
            if observations.len() != cut_count
                || !access.matches_source(&recovered)
                || !recovered.history_evidence().transitions_verified()
            {
                return Err(invalid());
            }
            return Ok(Some(NativeHumanHistory {
                recovered,
                observations,
                remaining_budget: budget,
                disclosure,
            }));
        }
        let mut observations = Vec::new();
        let mut previous_transition = None;
        let recovered = self.recover_observed(
            access.basis().game_id,
            store,
            programs,
            &mut budget,
            &mut |source, opening, group, checkpoint, budget| {
                let cut = HistoricalCut::from_verified_observation(
                    access,
                    source,
                    opening,
                    group,
                    checkpoint,
                    perspective,
                    completion,
                )?;
                let provenance = checkpoint.provenance().ok_or_else(invalid)?;
                let display = NativeImmutableDisplay::new(programs, provenance)
                    .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
                let rendered_cut = self.project_verified_cut(
                    store,
                    cut,
                    &display,
                    completion.map(|(authority, _)| authority),
                    RecordBudget::Exclusive(budget),
                    false,
                    cache,
                )?;
                observations.push(attach_forward_movements(
                    &mut previous_transition,
                    rendered_cut,
                ));
                Ok(())
            },
        )?;
        let Some(recovered) = recovered else {
            return Ok(None);
        };
        if !access.matches_source(&recovered)
            || !recovered.history_evidence().transitions_verified()
        {
            return Err(invalid());
        }
        Ok(Some(NativeHumanHistory {
            recovered,
            observations,
            remaining_budget: budget,
            disclosure,
        }))
    }
    #[allow(clippy::too_many_arguments)]
    fn project_verified_cut(
        &self,
        store: &NativeArtifactStore,
        cut: HistoricalCut<'_>,
        display: &dyn NativeDisplaySource,
        completion: Option<&HistoricalCompletionAuthority>,
        budget: RecordBudget<'_>,
        archive: bool,
        cache: Option<(&super::view::VerifiedViewCache, &str)>,
    ) -> Result<RenderedObservation, NativeSourceError> {
        let permit = completion
            .filter(|_| cut.full)
            .map(|authority| {
                crate::native_game::projection::HistoricalProjectionPermit::from_cut(
                    authority, &cut,
                )
                .map_err(|error| {
                    NativeSourceError(Failure::View(NativeViewError::Projection(error)))
                })
            })
            .transpose()?;
        let terminal =
            crate::native_game::NativeTerminal::derive(cut.checkpoint.state(), &cut.binding)
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?
                .map(|terminal| PlayerTerminal {
                    outcome: terminal.outcome(),
                    winner_seat_ids: terminal.winner_seat_ids().to_vec(),
                });
        let metadata = NativeProjectionMetadata {
            through_event_sequence: cut.through,
            // Historical cuts have no independently qualified per-decision clock.
            deadline_at: None,
            disclosure: if cut.full {
                NativeDisclosure::CompletedParticipant
            } else {
                NativeDisclosure::LiveParticipant
            },
        };
        let (receipt_id, view) = self.issue_verified_view_cached(
            store,
            super::view::ViewFrame {
                checkpoint: cut.checkpoint,
                binding: cut.binding,
                opening_receipt_id: cut.opening_receipt_id,
                checkpoint_id: cut.checkpoint_id,
                permit,
                archive,
            },
            &metadata,
            display,
            budget,
            cache,
        )?;
        let handles = crate::native_game::movements::ViewerHandleSnapshot::from_scope(
            view.scope(),
            view.snapshot(),
            metadata.disclosure,
            None,
        );
        let roster = view.scope().binding.seats.clone();
        let candidate = cut.checkpoint.candidate_arc();
        Ok(RenderedObservation {
            observation: NativeHistoricalObservation {
                receipt_id,
                checkpoint_id: cut.checkpoint_id,
                creator_receipt_id: cut.creator_receipt_id,
                view_ref: view.reference().clone(),
                event_id: cut.event_id,
                event_ref: cut.event_ref,
                state_ref: cut.checkpoint.reference().clone(),
                projection: view.into_projection(),
                terminal,
                forward_movements: None,
            },
            candidate,
            handles,
            roster,
        })
    }
}
