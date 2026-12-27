//! Issue/load the semantic SQL first-winner View, never regenerate its handles.
use super::rpc::RecordBudget;
use super::*;
use crate::native_game::input_codec::CachedVerifiedView;
use std::sync::{Arc, Mutex};

// A checkpoint belongs to one exact game cut. Different viewers and disclosures
// must still be able to build their private projections independently.
type ViewIssuance = (Uuid, Uuid, u8);
type IssuanceLock = Arc<Mutex<()>>;

#[derive(Clone, PartialEq, Eq, Hash)]
struct VerifiedViewCacheKey {
    game_id: Uuid,
    view_ref: String,
    state_ref: String,
    initial_ref: String,
    program_source_id: String,
    viewer: Uuid,
    disclosure: u8,
    through_event_sequence: String,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct VerifiedCutKey {
    game_id: Uuid,
    checkpoint_id: Uuid,
    opening_receipt_id: Uuid,
    state_ref: String,
    initial_ref: String,
    program_source_id: String,
    viewer: Uuid,
    disclosure: u8,
    through_event_sequence: String,
}

#[derive(Clone)]
struct CachedIssuedView {
    receipt_id: Uuid,
    view_ref: NativeArtifactRef,
    verified: Arc<CachedVerifiedView>,
}

const VERIFIED_VIEW_CACHE_CAPACITY: usize = 1_024;

/// Bounded in-process cache of verified `(view_ref, state_ref, program_source_id)`
/// projections and immutable SQL-winning live cuts. SQL still authorizes every
/// request and selects the winning `view_ref`; once a checkpoint's view is issued
/// by SQL, its `(receipt_id, view_ref)` is immutable for that exact cut.
pub(super) struct VerifiedViewCache {
    entries: Mutex<lru::LruCache<VerifiedViewCacheKey, Arc<CachedVerifiedView>>>,
    by_cut: Mutex<lru::LruCache<VerifiedCutKey, CachedIssuedView>>,
    issuing: Mutex<lru::LruCache<ViewIssuance, IssuanceLock>>,
}

impl VerifiedViewCache {
    pub(super) fn new() -> Self {
        let capacity = std::num::NonZeroUsize::new(VERIFIED_VIEW_CACHE_CAPACITY)
            .expect("non-zero view cache capacity");
        Self {
            entries: Mutex::new(lru::LruCache::new(capacity)),
            by_cut: Mutex::new(lru::LruCache::new(capacity)),
            issuing: Mutex::new(lru::LruCache::new(capacity)),
        }
    }

    fn issuance_lock(&self, key: ViewIssuance) -> IssuanceLock {
        let mut locks = self
            .issuing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(locks.get_or_insert(key, IssuanceLock::default))
    }

    fn get(&self, key: &VerifiedViewCacheKey) -> Option<Arc<CachedVerifiedView>> {
        self.entries
            .lock()
            .ok()
            .and_then(|mut guard| guard.get(key).cloned())
    }

    fn get_by_cut(&self, key: &VerifiedCutKey) -> Option<CachedIssuedView> {
        self.by_cut
            .lock()
            .ok()
            .and_then(|mut guard| guard.get(key).cloned())
    }

    fn record(&self, key: VerifiedViewCacheKey, value: Arc<CachedVerifiedView>) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.put(key, value);
        }
    }

    fn record_cut(&self, key: VerifiedCutKey, value: CachedIssuedView) {
        if let Ok(mut guard) = self.by_cut.lock() {
            guard.put(key, value);
        }
    }

    pub(super) fn evict_game(&self, game_id: Uuid) {
        if let Ok(mut guard) = self.entries.lock() {
            let keys: Vec<VerifiedViewCacheKey> = guard
                .iter()
                .filter(|(k, _)| k.game_id == game_id)
                .map(|(k, _)| k.clone())
                .collect();
            for key in keys {
                guard.pop(&key);
            }
        }
        if let Ok(mut guard) = self.by_cut.lock() {
            let keys: Vec<VerifiedCutKey> = guard
                .iter()
                .filter(|(k, _)| k.game_id == game_id)
                .map(|(k, _)| k.clone())
                .collect();
            for key in keys {
                guard.pop(&key);
            }
        }
    }

    pub(super) fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.by_cut.lock() {
            guard.clear();
        }
    }
}

fn disclosure_tag(kind: NativeDisclosure) -> u8 {
    match kind {
        NativeDisclosure::LiveParticipant => 0,
        NativeDisclosure::CompletedParticipant => 1,
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: String,
    #[serde(deserialize_with = "crate::provider_json::object")]
    basis: PlayerBasis,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    viewer_seat_id: Uuid,
    disclosure: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    opening_receipt_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    checkpoint_id: Uuid,
    through_event_sequence: Amount,
    view_ref: NativeArtifactRef,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    receipt_id: Uuid,
}
fn disclosure(kind: NativeDisclosure) -> &'static str {
    match kind {
        NativeDisclosure::LiveParticipant => "live",
        NativeDisclosure::CompletedParticipant => "completed",
    }
}

// Full information never enters the shared live cache. Permit-bound
// historical preparations can only be reused by their current issuance.
fn live_cache_eligible(disclosure: NativeDisclosure, historical_permit: bool) -> bool {
    !historical_permit && matches!(disclosure, NativeDisclosure::LiveParticipant)
}

fn charge_view_retention(
    budget: &mut RecordBudget<'_>,
    proposal: &NativeArtifactRef,
) -> Result<(), NativeSourceError> {
    // Retention writes then independently reads back the private bytes.
    budget.charge(1, proposal.size().checked_mul(2).ok_or_else(invalid)?)
}

fn charge_winning_view(
    budget: &mut RecordBudget<'_>,
    winner: &NativeArtifactRef,
    retained: Option<&NativeArtifactRef>,
) -> Result<bool, NativeSourceError> {
    // Always count the restore. Only the exact SQL winner can reuse the
    // authenticated readback already charged during this issuance.
    let reuse = retained == Some(winner);
    budget.charge(1, if reuse { 0 } else { winner.size() })?;
    Ok(reuse)
}

/// Exact issued SQL identity and its verified private registry/public snapshot.
pub struct IssuedNativePlayerView<'a> {
    receipt_id: Uuid,
    view: RestoredNativeView<'a>,
    pub(super) disclosure: NativeDisclosure,
    pub(super) checkpoint_ref: NativeArtifactRef,
}
impl<'a> IssuedNativePlayerView<'a> {
    /// Consume a read-only issuance and discard its private registry and locators.
    /// This moves only the public projection; native state remains borrowed.
    pub fn into_snapshot(self) -> crate::player_wire::PlayerSnapshot {
        self.view.into_snapshot()
    }
    /// Original SQL View identity for trusted native command preparation.
    pub fn receipt_id(&self) -> Uuid {
        self.receipt_id
    }
    /// Exact original registry and public snapshot, not a new handle allocation.
    pub fn view(&self) -> &RestoredNativeView<'a> {
        &self.view
    }
}
/// Existing human API name for the same actor-neutral issued player View.
/// Authority is still supplied by distinct human/controller access types.
pub type IssuedNativeHumanView<'a> = IssuedNativePlayerView<'a>;
/// Internal frame selected by current binding or the verified historical observer.
pub(super) struct ViewFrame<'a> {
    pub(super) checkpoint: &'a NativeCheckpoint,
    pub(super) binding: NativeBinding,
    pub(super) opening_receipt_id: Uuid,
    pub(super) checkpoint_id: Uuid,
    pub(super) permit: Option<crate::native_game::projection::HistoricalProjectionPermit<'a>>,
    pub(super) archive: bool,
}
/// A retained cut's claims, checked against SQL's existing semantic winner.
pub(super) struct ArchivedViewClaim<'a> {
    pub(super) basis: &'a PlayerBasis,
    pub(super) viewer: Uuid,
    pub(super) disclosure: NativeDisclosure,
    pub(super) opening: Uuid,
    pub(super) checkpoint: Uuid,
    pub(super) through: &'a Amount,
    pub(super) receipt: Uuid,
    pub(super) reference: &'a NativeArtifactRef,
}
impl NativeSourceRepository {
    /// Authenticate a retained View identity without issuing a replacement or
    /// executing the original native runtime. Private bytes are checked separately.
    pub(super) fn archived_view_source(
        &self,
        claim: ArchivedViewClaim<'_>,
        budget: &mut NativeRecoveryBudget,
    ) -> Result<NativeViewExpected, NativeSourceError> {
        let b = claim.basis;
        let expected = NativeViewExpected::new(
            claim.reference.clone(),
            b.clone(),
            claim.viewer,
            claim.disclosure,
            claim.through.clone(),
        )
        .map_err(|error| NativeSourceError(Failure::View(error)))?;
        let record = self.view_record("read_native_view_source", &json!({
            "p_game":b.game_id,"p_context":b.context_id,"p_epoch":b.epoch,
            "p_revision":b.revision,"p_viewer":claim.viewer,"p_disclosure":disclosure(claim.disclosure)
        }), &mut RecordBudget::Exclusive(budget))?.ok_or_else(invalid)?;
        if record.version != "native-view-v1"
            || record.basis != *b
            || record.viewer_seat_id != claim.viewer
            || record.disclosure != disclosure(claim.disclosure)
            || record.opening_receipt_id != claim.opening
            || record.checkpoint_id != claim.checkpoint
            || record.through_event_sequence != *claim.through
            || record.receipt_id != claim.receipt
            || record.view_ref != *claim.reference
        {
            return Err(invalid());
        }
        Ok(expected)
    }

    /// Read an existing View or retain/publish a new proposal and load SQL's winner.
    /// Current caller authority comes from human_access; refresh it before delivery.
    /// This is not a stream lifetime lease, card/display qualification or HTTP route.
    /// # Errors
    /// Rejects mismatched access/native cut/frontier, unauthorized full disclosure,
    /// transport/issuance drift or private artifact/registry/projection corruption.
    /// Concurrent proposals never replace the accepted winner. Cached reads do not
    /// create another proposal; publication always reloads the actual winning ref.
    pub fn issue_human_view<'a>(
        &self,
        store: &NativeArtifactStore,
        access: &NativeHumanAccess,
        recovered: &'a RecoveredNativeGame,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
    ) -> Result<IssuedNativeHumanView<'a>, NativeSourceError> {
        self.issue_human_view_cached(store, access, recovered, metadata, display, None)
    }

    pub(super) fn issue_human_view_cached<'a>(
        &self,
        store: &NativeArtifactStore,
        access: &NativeHumanAccess,
        recovered: &'a RecoveredNativeGame,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
        cache: Option<(&VerifiedViewCache, &str)>,
    ) -> Result<IssuedNativeHumanView<'a>, NativeSourceError> {
        let binding = access.bind(recovered)?;
        if metadata.through_event_sequence != *recovered.source().last_event_sequence()
            || metadata.disclosure == NativeDisclosure::CompletedParticipant
                && access.completed_disclosure().is_none()
        {
            return Err(invalid());
        }
        let (receipt_id, view) = self.issue_verified_view_cached(
            store,
            ViewFrame {
                checkpoint: recovered.checkpoint(),
                binding,
                opening_receipt_id: recovered.opening().receipt_ids().0,
                checkpoint_id: recovered.source().checkpoint_ids().0,
                permit: None,
                archive: false,
            },
            metadata,
            display,
            RecordBudget::Unmetered,
            cache,
        )?;
        Ok(IssuedNativeHumanView {
            receipt_id,
            view,
            disclosure: metadata.disclosure,
            checkpoint_ref: recovered.checkpoint().reference().clone(),
        })
    }
    /// Issue only the live player perspective of an exact source-bound AI seat.
    /// Caller owns fresh local/canonical authority checks around composition.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn issue_controller_view_cached<'a>(
        &self,
        store: &NativeArtifactStore,
        access: &NativeControllerAccess,
        proof: &crate::controller_possession::PossessedController,
        recovered: &'a RecoveredNativeGame,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
        cache: Option<(&VerifiedViewCache, &str)>,
    ) -> Result<IssuedNativePlayerView<'a>, NativeSourceError> {
        if !access.matches_controller(proof)
            || metadata.disclosure != NativeDisclosure::LiveParticipant
            || metadata.through_event_sequence != *recovered.source().last_event_sequence()
        {
            return Err(invalid());
        }
        let binding = access.bind(recovered)?;
        let (receipt_id, view) = self.issue_verified_view_cached(
            store,
            ViewFrame {
                checkpoint: recovered.checkpoint(),
                binding,
                opening_receipt_id: recovered.opening().receipt_ids().0,
                checkpoint_id: recovered.source().checkpoint_ids().0,
                permit: None,
                archive: false,
            },
            metadata,
            display,
            RecordBudget::Unmetered,
            cache,
        )?;
        Ok(IssuedNativePlayerView {
            receipt_id,
            view,
            disclosure: metadata.disclosure,
            checkpoint_ref: recovered.checkpoint().reference().clone(),
        })
    }

    pub(super) fn issue_verified_view_cached<'a>(
        &self,
        store: &NativeArtifactStore,
        frame: ViewFrame<'a>,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
        mut budget: RecordBudget<'_>,
        cache: Option<(&VerifiedViewCache, &str)>,
    ) -> Result<(Uuid, RestoredNativeView<'a>), NativeSourceError> {
        let basis = frame.checkpoint.basis().clone();
        let viewer = frame.binding.viewer;
        let kind = disclosure(metadata.disclosure);
        let cut_key = (frame.permit.is_none() && matches!(budget, RecordBudget::Unmetered))
            .then(|| {
                cache.map(|(_, program_source_id)| VerifiedCutKey {
                    game_id: basis.game_id,
                    checkpoint_id: frame.checkpoint_id,
                    opening_receipt_id: frame.opening_receipt_id,
                    state_ref: frame.checkpoint.reference().as_str().to_owned(),
                    initial_ref: frame.checkpoint.initial_reference().as_str().to_owned(),
                    program_source_id: program_source_id.to_owned(),
                    viewer,
                    disclosure: disclosure_tag(metadata.disclosure),
                    through_event_sequence: metadata.through_event_sequence.to_string(),
                })
            })
            .flatten();
        if let (Some((view_cache, _)), Some(key)) = (cache, cut_key.as_ref())
            && let Some(issued) = view_cache.get_by_cut(key)
        {
            let view = RestoredNativeView::from_cached(
                frame.checkpoint.state(),
                frame.binding,
                issued.view_ref,
                (*issued.verified).clone(),
            )
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            return Ok((issued.receipt_id, view));
        }
        // The command response and the revision stream often request the same
        // view concurrently. Serialize that cut *before* consulting SQL, so the
        // second reader sees the winner instead of generating another registry,
        // probing every action and uploading a losing artifact. This is synchronous
        // worker code. No cache-wide lock is held across projection or storage.
        // Eviction or a separate process can still race, so SQL remains decisive.
        let gate = cache.map(|(cache, _)| {
            cache.issuance_lock((
                frame.checkpoint_id,
                viewer,
                disclosure_tag(metadata.disclosure),
            ))
        });
        let _issuance = gate.as_ref().map(|gate| {
            gate.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        });
        // Re-check after acquiring the per-cut lock in case the prior waiter just populated it.
        if let (Some((view_cache, _)), Some(key)) = (cache, cut_key.as_ref())
            && let Some(issued) = view_cache.get_by_cut(key)
        {
            let view = RestoredNativeView::from_cached(
                frame.checkpoint.state(),
                frame.binding,
                issued.view_ref,
                (*issued.verified).clone(),
            )
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            return Ok((issued.receipt_id, view));
        }
        let mut arguments = json!({"p_game":basis.game_id,"p_context":basis.context_id,"p_epoch":basis.epoch,"p_revision":basis.revision,"p_viewer":viewer,"p_disclosure":kind});
        let mut record = self.view_record("read_native_view_source", &arguments, &mut budget)?;
        let (retained, prepared_verified) = if record.is_none() {
            let proposal = match frame.permit.as_ref() {
                Some(permit) => crate::native_game::input_codec::prepare_historical_view(
                    frame.checkpoint.state(),
                    frame.binding.clone(),
                    metadata,
                    display,
                    permit,
                ),
                None => prepare_view(
                    frame.checkpoint.state(),
                    frame.binding.clone(),
                    metadata,
                    display,
                ),
            }
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            charge_view_retention(&mut budget, proposal.reference())?;
            let (artifact, verified) = proposal
                .retain_new_with_verified(store)
                .map_err(|error| NativeSourceError(Failure::View(error)))?;
            arguments["p_view_ref"] = json!(artifact.reference().as_str());
            record = self.view_record("publish_native_view_source", &arguments, &mut budget)?;
            (Some(artifact), Some(verified))
        } else {
            (None, None)
        };
        let record = record.ok_or_else(invalid)?;
        if record.version != "native-view-v1"
            || record.basis != basis
            || record.viewer_seat_id != viewer
            || record.disclosure != kind
            || record.opening_receipt_id != frame.opening_receipt_id
            || record.checkpoint_id != frame.checkpoint_id
            || record.through_event_sequence != metadata.through_event_sequence
        {
            return Err(invalid());
        }
        let expected = NativeViewExpected::new(
            record.view_ref,
            basis,
            viewer,
            metadata.disclosure,
            record.through_event_sequence,
        )
        .map_err(|error| NativeSourceError(Failure::View(error)))?;
        let sql_accepted_ours = charge_winning_view(
            &mut budget,
            expected.reference(),
            retained.as_ref().map(|artifact| artifact.reference()),
        )?;
        let cache =
            cache.filter(|_| live_cache_eligible(metadata.disclosure, frame.permit.is_some()));
        let cache_key = cache.map(|(_, program_source_id)| VerifiedViewCacheKey {
            game_id: frame.checkpoint.basis().game_id,
            view_ref: expected.reference().as_str().to_owned(),
            state_ref: frame.checkpoint.reference().as_str().to_owned(),
            initial_ref: frame.checkpoint.initial_reference().as_str().to_owned(),
            program_source_id: program_source_id.to_owned(),
            viewer,
            disclosure: disclosure_tag(metadata.disclosure),
            through_event_sequence: metadata.through_event_sequence.to_string(),
        });
        let source = frame.checkpoint.state();
        // Only the issuing call has the verified projection matching the
        // authenticated write and exact SQL winner. Do not inflate the same
        // bytes and project again. A prior or competing winner must still
        // be authenticated independently, including its expansion budget.
        if sql_accepted_ours {
            let verified = prepared_verified.ok_or_else(invalid)?;
            let view =
                RestoredNativeView::from_verified(source, frame.binding, &expected, verified)
                    .map_err(|error| NativeSourceError(Failure::View(error)))?;
            if !frame.archive
                && let Some((view_cache, _)) = cache
                && (cache_key.is_some() || cut_key.is_some())
            {
                let shared = Arc::new(view.to_cached());
                if let Some(key) = cache_key {
                    view_cache.record(key, Arc::clone(&shared));
                }
                if let Some(key) = cut_key {
                    view_cache.record_cut(
                        key,
                        CachedIssuedView {
                            receipt_id: record.receipt_id,
                            view_ref: expected.reference().clone(),
                            verified: shared,
                        },
                    );
                }
            }
            return Ok((record.receipt_id, view));
        }
        if let (Some((view_cache, _)), Some(key)) = (cache, cache_key.as_ref())
            && let Some(cached) = view_cache.get(key)
        {
            let view = RestoredNativeView::from_verified(
                source,
                frame.binding,
                &expected,
                (*cached).clone(),
            )
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            if let (Some((view_cache, _)), Some(cut)) = (cache, cut_key) {
                view_cache.record_cut(
                    cut,
                    CachedIssuedView {
                        receipt_id: record.receipt_id,
                        view_ref: expected.reference().clone(),
                        verified: cached,
                    },
                );
            }
            return Ok((record.receipt_id, view));
        }
        let view = if let Some(permit) = frame.permit.as_ref() {
            let artifact = store
                .read(
                    expected.reference(),
                    frame.checkpoint.basis().game_id,
                    frame.checkpoint.basis().context_id,
                    NativeArtifactRole::View,
                )
                .map_err(|e| NativeSourceError(Failure::Artifact(e)))?;
            let extra = crate::native_game::artifacts::packed_json::extra_bytes(artifact.bytes())
                .ok_or_else(invalid)?;
            budget.charge(0, extra)?;
            crate::native_game::input_codec::restore_historical_view(
                artifact,
                &expected,
                source,
                frame.binding,
                display,
                permit,
            )
        } else {
            load_view(store, &expected, source, frame.binding, display)
        }
        .map_err(|error| NativeSourceError(Failure::View(error)))?;
        if !frame.archive
            && let (Some((view_cache, _)), Some(key)) = (cache, cache_key)
        {
            let cached = Arc::new(view.to_cached());
            view_cache.record(key, Arc::clone(&cached));
            if let Some(cut) = cut_key {
                view_cache.record_cut(
                    cut,
                    CachedIssuedView {
                        receipt_id: record.receipt_id,
                        view_ref: expected.reference().clone(),
                        verified: cached,
                    },
                );
            }
        }
        Ok((record.receipt_id, view))
    }

    /// Read an already-issued live player View without ever publishing or writing
    /// any SQL record or artifact. Returns `Ok(None)` when no view exists for this cut.
    pub(super) fn read_existing_live_view<'a>(
        &self,
        store: &NativeArtifactStore,
        binding: NativeBinding,
        recovered: &'a RecoveredNativeGame,
        display: &dyn NativeDisplaySource,
    ) -> Result<Option<RestoredNativeView<'a>>, NativeSourceError> {
        let basis = recovered.checkpoint().basis().clone();
        let viewer = binding.viewer;
        let kind = disclosure(NativeDisclosure::LiveParticipant);
        let arguments = json!({
            "p_game": basis.game_id,
            "p_context": basis.context_id,
            "p_epoch": basis.epoch,
            "p_revision": basis.revision,
            "p_viewer": viewer,
            "p_disclosure": kind,
        });
        let mut budget = RecordBudget::Unmetered;
        let Some(record) = self.view_record("read_native_view_source", &arguments, &mut budget)?
        else {
            return Ok(None);
        };
        let through = recovered.source().last_event_sequence();
        if record.version != "native-view-v1"
            || record.basis != basis
            || record.viewer_seat_id != viewer
            || record.disclosure != kind
            || record.opening_receipt_id != recovered.opening().receipt_ids().0
            || record.checkpoint_id != recovered.source().checkpoint_ids().0
            || record.through_event_sequence != *through
        {
            return Err(invalid());
        }
        let expected = NativeViewExpected::new(
            record.view_ref,
            basis,
            viewer,
            NativeDisclosure::LiveParticipant,
            record.through_event_sequence,
        )
        .map_err(|error| NativeSourceError(Failure::View(error)))?;
        let view = load_view(
            store,
            &expected,
            recovered.checkpoint().state(),
            binding,
            display,
        )
        .map_err(|error| NativeSourceError(Failure::View(error)))?;
        Ok(Some(view))
    }

    fn view_record(
        &self,
        name: &str,
        arguments: &serde_json::Value,
        budget: &mut RecordBudget<'_>,
    ) -> Result<Option<Record>, NativeSourceError> {
        let response: ObjectResponse<Record> =
            self.native_record_metered(name, arguments, budget)?;
        match response.0 {
            ApiResponse::Success { data } => Ok(Some(data)),
            ApiResponse::Fail { data }
                if data.len() == 1
                    && data.get("view").is_some_and(|value| value == "unavailable") =>
            {
                Ok(None)
            }
            _ => Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_replay_never_uses_the_live_cache_for_a_historical_permit_or_completed_view() {
        for permit in [false, true] {
            assert!(!live_cache_eligible(
                NativeDisclosure::CompletedParticipant,
                permit
            ));
            assert_eq!(
                live_cache_eligible(NativeDisclosure::LiveParticipant, permit),
                !permit
            );
        }
    }

    #[test]
    fn full_replay_charges_write_and_readback_once_for_the_exact_sql_winner() {
        let game = Uuid::new_v4();
        let context = Uuid::new_v4();
        let view = |bytes: &[u8]| {
            NativeArtifactRef::for_bytes(game, context, NativeArtifactRole::View, bytes).unwrap()
        };
        let proposal = view(b"proposed");
        let other = view(b"competed");
        let cost = 2 * proposal.size();
        let mut budget = NativeRecoveryBudget::new(2, cost).unwrap();
        let mut meter = RecordBudget::Exclusive(&mut budget);
        charge_view_retention(&mut meter, &proposal).unwrap();
        assert!(charge_winning_view(&mut meter, &proposal, Some(&proposal)).unwrap());
        assert_eq!(budget.remaining(), (0, 0));

        // A different digest of the same size must still pay for a fresh read.
        for retained in [Some(&proposal), None] {
            let spent = if retained.is_some() { cost } else { 0 };
            let mut budget = NativeRecoveryBudget::new(2, spent + other.size() - 1).unwrap();
            let mut meter = RecordBudget::Exclusive(&mut budget);
            if let Some(reference) = retained {
                charge_view_retention(&mut meter, reference).unwrap();
            }
            assert!(matches!(
                charge_winning_view(&mut meter, &other, retained),
                Err(NativeSourceError(Failure::Checkpoint(
                    NativeCheckpointError::Budget
                )))
            ));
            assert_eq!(
                budget.remaining(),
                (2 - usize::from(retained.is_some()), other.size() - 1)
            );
            let mut budget = NativeRecoveryBudget::new(1, other.size()).unwrap();
            let mut meter = RecordBudget::Exclusive(&mut budget);
            assert!(!charge_winning_view(&mut meter, &other, retained).unwrap());
            assert_eq!(budget.remaining(), (0, 0));
        }
    }

    #[test]
    fn concurrent_issuance_only_waits_for_the_same_cut_viewer_and_disclosure() {
        let cache = VerifiedViewCache::new();
        let checkpoint = Uuid::new_v4();
        let viewer = Uuid::new_v4();
        let first = cache.issuance_lock((checkpoint, viewer, 0));
        let holding = first.lock().unwrap();
        let duplicate = cache.issuance_lock((checkpoint, viewer, 0));
        assert!(matches!(
            duplicate.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        for key in [
            (checkpoint, Uuid::new_v4(), 0),
            (Uuid::new_v4(), viewer, 0),
            (checkpoint, viewer, 1),
        ] {
            assert!(cache.issuance_lock(key).try_lock().is_ok());
        }
        drop(holding);
        assert!(duplicate.try_lock().is_ok());
    }
}
