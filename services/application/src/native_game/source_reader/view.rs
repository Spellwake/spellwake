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
    verified: CachedVerifiedView,
}

/// Bounded in-process cache of verified `(view_ref, state_ref, program_source_id)`
/// projections and immutable SQL-winning live cuts. SQL still authorizes every
/// request and selects the winning `view_ref`; once a checkpoint's view is issued
/// by SQL, its `(receipt_id, view_ref)` is immutable for that exact cut.
pub(super) struct VerifiedViewCache {
    entries: Mutex<lru::LruCache<VerifiedViewCacheKey, CachedVerifiedView>>,
    by_cut: Mutex<lru::LruCache<VerifiedCutKey, CachedIssuedView>>,
    issuing: Mutex<lru::LruCache<ViewIssuance, IssuanceLock>>,
}

impl VerifiedViewCache {
    pub(super) fn new() -> Self {
        let capacity = std::num::NonZeroUsize::new(16_384).expect("non-zero view cache capacity");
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

    fn get(&self, key: &VerifiedViewCacheKey) -> Option<CachedVerifiedView> {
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

    fn record(&self, key: VerifiedViewCacheKey, value: CachedVerifiedView) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.put(key, value);
        }
    }

    fn record_cut(&self, key: VerifiedCutKey, value: CachedIssuedView) {
        if let Ok(mut guard) = self.by_cut.lock() {
            guard.put(key, value);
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
                issued.verified,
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
                issued.verified,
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
            // Retention writes then independently reads back the private bytes.
            let bytes = proposal
                .reference()
                .size()
                .checked_mul(2)
                .ok_or_else(invalid)?;
            budget.charge(1, bytes)?;
            let (artifact, verified) = if frame.archive {
                let artifact = proposal
                    .retain_for_archive(store)
                    .map_err(|error| NativeSourceError(Failure::View(error)))?;
                (artifact, None)
            } else {
                proposal
                    .retain_new_with_verified(store)
                    .map_err(|error| NativeSourceError(Failure::View(error)))?
            };
            arguments["p_view_ref"] = json!(artifact.reference().as_str());
            record = self.view_record("publish_native_view_source", &arguments, &mut budget)?;
            (Some(artifact), verified)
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
        budget.charge(1, expected.reference().size())?;
        let cache_key = cache.map(|(_, program_source_id)| VerifiedViewCacheKey {
            view_ref: expected.reference().as_str().to_owned(),
            state_ref: frame.checkpoint.reference().as_str().to_owned(),
            initial_ref: frame.checkpoint.initial_reference().as_str().to_owned(),
            program_source_id: program_source_id.to_owned(),
            viewer,
            disclosure: disclosure_tag(metadata.disclosure),
            through_event_sequence: metadata.through_event_sequence.to_string(),
        });
        // Concurrent writers may race. Reuse authenticated bytes / verified projection
        // only when SQL accepted our exact content-addressed artifact.
        let sql_accepted_ours = retained
            .as_ref()
            .is_some_and(|artifact| artifact.reference() == expected.reference());
        let source = frame.checkpoint.state();
        if sql_accepted_ours
            && frame.permit.is_none()
            && let Some(verified) = prepared_verified
        {
            if let (Some((view_cache, _)), Some(key)) = (cache, cache_key) {
                view_cache.record(key, verified.clone());
            }
            if let (Some((view_cache, _)), Some(key)) = (cache, cut_key) {
                view_cache.record_cut(
                    key,
                    CachedIssuedView {
                        receipt_id: record.receipt_id,
                        view_ref: expected.reference().clone(),
                        verified: verified.clone(),
                    },
                );
            }
            let view = RestoredNativeView::from_cached(
                source,
                frame.binding,
                expected.reference().clone(),
                verified,
            )
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            return Ok((record.receipt_id, view));
        }
        if frame.permit.is_none()
            && let (Some((view_cache, _)), Some(key)) = (cache, cache_key.as_ref())
            && let Some(cached) = view_cache.get(key)
        {
            if let (Some((view_cache, _)), Some(cut)) = (cache, cut_key) {
                view_cache.record_cut(
                    cut,
                    CachedIssuedView {
                        receipt_id: record.receipt_id,
                        view_ref: expected.reference().clone(),
                        verified: cached.clone(),
                    },
                );
            }
            let view = RestoredNativeView::from_cached(
                source,
                frame.binding,
                expected.reference().clone(),
                cached,
            )
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            return Ok((record.receipt_id, view));
        }
        let retained = retained.filter(|artifact| artifact.reference() == expected.reference());
        let view = match (retained, frame.permit.as_ref()) {
            (Some(artifact), Some(permit)) => {
                crate::native_game::input_codec::restore_historical_view(
                    artifact,
                    &expected,
                    source,
                    frame.binding,
                    display,
                    permit,
                )
            }
            (Some(artifact), None) => crate::native_game::input_codec::restore_view(
                artifact,
                &expected,
                source,
                frame.binding,
                display,
            ),
            (None, Some(permit)) => crate::native_game::input_codec::load_historical_view(
                store,
                &expected,
                source,
                frame.binding,
                display,
                permit,
            ),
            (None, None) => load_view(store, &expected, source, frame.binding, display),
        }
        .map_err(|error| NativeSourceError(Failure::View(error)))?;
        if frame.permit.is_none()
            && let (Some((view_cache, _)), Some(key)) = (cache, cache_key)
        {
            let cached = view.to_cached();
            view_cache.record(key, cached.clone());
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
