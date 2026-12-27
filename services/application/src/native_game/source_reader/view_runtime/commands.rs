//! Actual human mutation orchestration using shared frozen native resources.
use super::*;
use crate::native_game::cast_batch::CastStep;
use crate::{
    native_game::source_reader::{
        command::{NativePlayerAuthority, NativePlayerCommit},
        rule_rejection::RuleRejection,
    },
    player_wire::{PlayerCommand, PlayerCommandAck},
};

const ENTROPY_REFILL_THRESHOLD: usize = 256;
const ENTROPY_REFILL_WORDS: usize = 512;
fn refusal(field: &str, reason: &str) -> ApiResponse<PlayerCommandAck> {
    ApiResponse::Fail {
        data: std::collections::BTreeMap::from([(field.to_owned(), reason.to_owned())]),
    }
}
impl NativeGameRuntime {
    /// Execute a current human intent with explicit trusted process ownership.
    /// The HTTP route verifies no prior original exists before calling this method,
    /// avoiding a redundant back-to-back RPC while still recovering races on error.
    /// SQL owns final actor/cut/host fencing and durable success or actual rule rejection.
    /// # Errors
    /// Source/runtime/registry/retention/clock/budget/internal native failures are
    /// safe service errors, never fabricated permanent player rejections.
    pub(crate) fn command_current_checked(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        owner: &NativeHostOwner,
        access: &NativeHumanAccess,
        original: &PlayerCommand,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        let authority = NativePlayerAuthority::Human(actor, access);
        if matches!(
            original.action,
            crate::player_wire::PlayerAction::Pass {}
                | crate::player_wire::PlayerAction::Concede {}
        ) {
            return match self
                .command_viewless_pass_or_concede(repository, authority, owner, original)
            {
                Ok(response) => Ok(response),
                Err(error) => match authority.original(repository, original) {
                    Ok(Some(response)) => Ok(response),
                    _ => Err(error),
                },
            };
        }
        self.command_after_original(repository, authority, owner, original, None, true)
    }

    /// Atomically pre-validate a human mana-and-cast batch (0..=32 mana activations
    /// followed by one cast or activation) against the current owned checkpoint before
    /// committing each validated step. If any step in the batch is illegal, zero mana
    /// activations are committed.
    /// # Errors
    /// Returns safe source/runtime failures. Rule/batch rejections return `ApiResponse::Fail`.
    pub(crate) fn human_cast_batch_checked(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        owner: &NativeHostOwner,
        access: &NativeHumanAccess,
        originals: &[PlayerCommand],
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        self.player_cast_batch(
            repository,
            NativePlayerAuthority::Human(actor, access),
            owner,
            originals,
        )
    }

    pub(super) fn player_cast_batch(
        &self,
        repository: &NativeSourceRepository,
        authority: NativePlayerAuthority<'_>,
        owner: &NativeHostOwner,
        originals: &[PlayerCommand],
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        let Some(first) = originals.first() else {
            return Ok(refusal("batch", "invalid mana-and-cast batch"));
        };
        if originals.len() > crate::native_game::legal_surface::MAX_CAST_BATCH_TAPS + 1 {
            return Ok(refusal("batch", "invalid mana-and-cast batch"));
        }
        #[cfg(debug_assertions)]
        if originals.iter().any(|cmd| {
            matches!(
                cmd.action,
                crate::player_wire::PlayerAction::Developer { .. }
            )
        }) {
            return Ok(refusal("action", "not permitted"));
        }
        let Some(recovered) = repository.recover_owned_history_cached(
            first.basis.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            owner,
            &self.checkpoints,
        )?
        else {
            return Ok(refusal("game", "unavailable"));
        };
        if !authority.matches_source(&recovered) || !authority.active() {
            return Ok(refusal("basis", "stale"));
        }
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
        let metadata = NativeProjectionMetadata {
            through_event_sequence: recovered.source().last_event_sequence().clone(),
            deadline_at: None,
            disclosure: NativeDisclosure::LiveParticipant,
        };
        let issued = authority.issue_cached(
            repository,
            &self.store,
            &recovered,
            &metadata,
            &display,
            Some((&self.views, self.programs.identity().hex())),
        )?;
        let batch = match issued.view().scope().prepare_cast_batch(originals) {
            Ok(batch) => batch,
            Err(crate::native_game::NativeCastBatchError::Bridge { cause, .. })
                if cause.probe_unavailable() =>
            {
                return Err(NativeSourceError(Failure::Bridge(cause)));
            }
            Err(error) => return Ok(refusal("batch", &error.to_string())),
        };
        if originals.len() == 1 {
            let step = batch.steps().next().ok_or_else(invalid)?;
            return self.command_after_original(
                repository,
                authority,
                owner,
                first,
                Some(step),
                matches!(authority, NativePlayerAuthority::Controller(..)),
            );
        }

        // Atomic multi-step cast batch: retain all step artifacts, chain checkpoints &
        // BO3 clock paused flags, then commit all steps in ONE SQL transaction via
        // `submit_native_{human,controller}_cast_batch` (zero intermediate View publications).
        let (op_owner, fence, _, _, _) = recovered.source().operational_basis();
        let runtime_id = recovered.opening().runtime_id();
        let program_source_id = recovered.opening().program_source_id();
        let root_view_receipt_id = issued.receipt_id();
        let root_revision = first.basis.revision;

        let mut prior_checkpoint = recovered.checkpoint().clone();
        let mut prior_paused: Option<std::collections::BTreeMap<Uuid, bool>> = None;
        let mut step_payloads: Vec<serde_json::Value> = Vec::with_capacity(originals.len());
        let mut movement_steps: Vec<(NativeCheckpoint, NativeCheckpoint)> =
            Vec::with_capacity(originals.len());
        let mut final_command: Option<PlayerCommand> = None;

        for (index, (intent, step)) in originals.iter().zip(batch.steps()).enumerate() {
            let mut step_cmd = intent.clone();
            step_cmd.basis = prior_checkpoint.basis().clone();
            let input = self
                .store
                .retain_new(
                    step_cmd.basis.game_id,
                    step_cmd.basis.context_id,
                    NativeArtifactRole::Input,
                    step.record(),
                )
                .map_err(|error| NativeSourceError(Failure::Artifact(error)))?;
            let next = prior_checkpoint
                .append(
                    &self.store,
                    input.clone(),
                    NativeCheckpointInput::Player,
                    authority.viewer(),
                )
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            if next.candidate() != step.candidate() {
                return Err(invalid());
            }
            let event_proof = next
                .prepare_activity_event()
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            let results_proof = next
                .prepare_activity_results()
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            let (state_res, event_res, results_res) = std::thread::scope(|scope| {
                let store = &self.store;
                let state_handle = scope.spawn(|| next.retain_new(store));
                let event_handle = scope.spawn(|| event_proof.retain_new(store));
                let results_res = results_proof.retain_new(store);
                let state_res = state_handle
                    .join()
                    .map_err(|_| NativeCheckpointError::Invalid)
                    .and_then(|res| res);
                let event_res = event_handle
                    .join()
                    .map_err(|_| NativeCheckpointError::Invalid)
                    .and_then(|res| res);
                (state_res, event_res, results_res)
            });
            state_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            event_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            results_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;

            let (candidate, next_paused) = recovered.prepare_activity_candidate_between(
                &prior_checkpoint,
                &next,
                prior_paused.as_ref(),
            )?;
            let raw_candidate: &serde_json::value::RawValue =
                serde_json::from_str(candidate.original_json()).map_err(|error| {
                    NativeSourceError(Failure::Backend(BackendError::caused("candidate", error)))
                })?;
            let prepared = if index == 0 {
                json!({
                    "version": "native-player-accept-v1",
                    "basis": step_cmd.basis,
                    "actorSeatId": authority.viewer(),
                    "viewReceiptId": root_view_receipt_id,
                    "runtimeId": runtime_id,
                    "programSourceId": program_source_id,
                    "owner": op_owner,
                    "fenceEpoch": fence,
                    "inputRef": input,
                    "candidate": raw_candidate,
                })
            } else {
                json!({
                    "version": "native-player-accept-v1",
                    "basis": step_cmd.basis,
                    "actorSeatId": authority.viewer(),
                    "batchRootViewReceiptId": root_view_receipt_id,
                    "batchRootRevision": root_revision,
                    "runtimeId": runtime_id,
                    "programSourceId": program_source_id,
                    "owner": op_owner,
                    "fenceEpoch": fence,
                    "inputRef": input,
                    "candidate": raw_candidate,
                })
            };
            step_payloads.push(json!({
                "original": step_cmd,
                "prepared": prepared,
            }));
            final_command = Some(step_cmd);
            prior_paused = Some(next_paused);
            movement_steps.push((prior_checkpoint, next.clone()));
            prior_checkpoint = next;
        }

        let final_cmd = final_command.ok_or_else(invalid)?;
        let steps_json = serde_json::Value::Array(step_payloads);
        let committed = authority.submit_cast_batch(repository, &final_cmd, &steps_json)?;
        if matches!(committed, ApiResponse::Success { .. }) {
            let next_evidence = match recovered.history_evidence() {
                NativeHistoryEvidence::HistoricalUnqualified => {
                    NativeHistoryEvidence::HistoricalUnqualified
                }
                _ => NativeHistoryEvidence::ActivityTransitionsV1,
            };
            let delta = u64::try_from(originals.len()).unwrap_or(1);
            let mut running_seq = recovered.source().last_event_sequence().clone();
            for (step_prior, step_next) in &movement_steps {
                if let Ok(next_step_seq) = running_seq.checked_add(&crate::amount::Amount::from(1))
                {
                    self.record_movement_step(
                        first.basis.game_id,
                        first.basis.context_id,
                        running_seq,
                        next_step_seq.clone(),
                        step_prior,
                        step_next,
                    );
                    running_seq = next_step_seq;
                }
            }
            if let Ok(next_seq) = recovered
                .source()
                .last_event_sequence()
                .checked_add(&crate::amount::Amount::from(delta))
            {
                self.checkpoints.record(
                    first.basis.game_id,
                    recovered.checkpoint().initial_reference().as_str(),
                    self.programs.identity().hex(),
                    prior_checkpoint.clone(),
                    Some((next_evidence, next_seq)),
                );
            }
            if prior_checkpoint.state().outcome().is_some() {
                self.views.evict_game(first.basis.game_id);
            }
            if prior_checkpoint.state().outcome().is_none()
                && prior_checkpoint
                    .state()
                    .entropy()
                    .is_some_and(|tape| tape.needs_refill(ENTROPY_REFILL_THRESHOLD))
                && let Err(err) = self.refill_entropy_best_effort(
                    repository,
                    owner,
                    authority.viewer(),
                    first.basis.game_id,
                )
            {
                tracing::warn!(
                    game_id = %first.basis.game_id,
                    error = %err,
                    "best-effort mid-game entropy refill failed"
                );
            }
            if matches!(authority, NativePlayerAuthority::Human(..)) {
                anti_rope::account_human_action_turn_clock_best_effort(
                    repository,
                    first.basis.game_id,
                    authority.viewer(),
                    recovered.checkpoint(),
                    &prior_checkpoint,
                );
            }
            self.archive_after_commit(
                repository,
                authority,
                prior_checkpoint.state().outcome().is_some(),
            );
            self.notify_game(first.basis.game_id, prior_checkpoint.basis().revision.get());
        }
        Ok(committed)
    }

    /// Viewless commit fast path strictly for handle-free `Pass` and `Concede` commands.
    /// Skips View projection, legal-surface probing, Storage View upload, and `publish_native_view_source`.
    pub(super) fn command_viewless_pass_or_concede(
        &self,
        repository: &NativeSourceRepository,
        authority: NativePlayerAuthority<'_>,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        if !matches!(
            original.action,
            crate::player_wire::PlayerAction::Pass {}
                | crate::player_wire::PlayerAction::Concede {}
        ) {
            return Err(invalid());
        }
        original.validate().map_err(|_| invalid())?;
        if !authority.valid()? {
            return Err(invalid());
        }
        let current = authority.basis();
        if original.basis.game_id != current.game_id
            || original.basis.context_id != current.context_id
            || original.basis.epoch != current.epoch
            || original.basis.revision > current.revision
        {
            return Ok(refusal("basis", "invalid"));
        }
        if original.basis != current || !authority.active() {
            return authority.stale(repository, original);
        }
        #[cfg(test)]
        if let Some(hook) = &self.before_command_recovery {
            hook(repository);
        }
        let Some(recovered) = repository.recover_owned_history_cached(
            original.basis.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            owner,
            &self.checkpoints,
        )?
        else {
            return Ok(refusal("game", "unavailable"));
        };
        if !authority.matches_source(&recovered) {
            return authority.stale_after_observation(repository, original);
        }
        let binding = recovered
            .checkpoint()
            .binding(authority.viewer())
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let scope = NativeScope::new(recovered.checkpoint().state(), binding.clone())
            .map_err(|error| NativeSourceError(Failure::Bridge(error)))?;
        let proposal = match scope.propose(original) {
            Ok(proposal) => proposal,
            Err(_) => {
                // Fall back to standard view-backed rejection path if the engine rejects.
                return self
                    .command_after_original(repository, authority, owner, original, None, true);
            }
        };
        let encoded = scope
            .encode_input(&proposal)
            .map_err(|error| NativeSourceError(Failure::Input(error)))?;
        let input = self
            .store
            .retain_new(
                original.basis.game_id,
                original.basis.context_id,
                NativeArtifactRole::Input,
                &encoded,
            )
            .map_err(|error| NativeSourceError(Failure::Artifact(error)))?;
        let next = recovered
            .checkpoint()
            .append(
                &self.store,
                input,
                NativeCheckpointInput::Player,
                authority.viewer(),
            )
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        if next.candidate() != proposal.candidate() {
            return Err(invalid());
        }
        let event_proof = next
            .prepare_activity_event()
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let results_proof = next
            .prepare_activity_results()
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let (state_res, event_res, results_res) = std::thread::scope(|scope| {
            let store = &self.store;
            let state_handle = scope.spawn(|| next.retain_new(store));
            let event_handle = scope.spawn(|| event_proof.retain_new(store));
            let results_res = results_proof.retain_new(store);
            let state_res = state_handle
                .join()
                .map_err(|_| NativeCheckpointError::Invalid)
                .and_then(|res| res);
            let event_res = event_handle
                .join()
                .map_err(|_| NativeCheckpointError::Invalid)
                .and_then(|res| res);
            (state_res, event_res, results_res)
        });
        state_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        event_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        results_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let candidate = recovered.prepare_activity_candidate(&next)?;
        #[cfg(test)]
        self.observe_delivery(TestDeliveryStage::CommandCommit, repository, &recovered);
        let committed = repository.commit_player_viewless(
            &self.store,
            authority,
            &recovered,
            &binding,
            original,
            &next,
            &candidate,
        )?;
        if matches!(committed, ApiResponse::Success { .. }) {
            let next_evidence = match recovered.history_evidence() {
                NativeHistoryEvidence::HistoricalUnqualified => {
                    NativeHistoryEvidence::HistoricalUnqualified
                }
                _ => NativeHistoryEvidence::ActivityTransitionsV1,
            };
            if let Ok(next_seq) = recovered
                .source()
                .last_event_sequence()
                .checked_add(&crate::amount::Amount::from(1))
            {
                self.record_movement_step(
                    original.basis.game_id,
                    original.basis.context_id,
                    recovered.source().last_event_sequence().clone(),
                    next_seq.clone(),
                    recovered.checkpoint(),
                    &next,
                );
                self.checkpoints.record(
                    original.basis.game_id,
                    recovered.checkpoint().initial_reference().as_str(),
                    self.programs.identity().hex(),
                    next.clone(),
                    Some((next_evidence, next_seq)),
                );
                if next.state().outcome().is_some() {
                    self.views.evict_game(original.basis.game_id);
                }
            }
            if next.state().outcome().is_none()
                && next
                    .state()
                    .entropy()
                    .is_some_and(|tape| tape.needs_refill(ENTROPY_REFILL_THRESHOLD))
                && let Err(err) = self.refill_entropy_best_effort(
                    repository,
                    owner,
                    authority.viewer(),
                    original.basis.game_id,
                )
            {
                tracing::warn!(
                    game_id = %original.basis.game_id,
                    error = %err,
                    "best-effort mid-game entropy refill failed"
                );
            }
            if matches!(authority, NativePlayerAuthority::Human(..)) {
                anti_rope::account_human_action_turn_clock_best_effort(
                    repository,
                    original.basis.game_id,
                    authority.viewer(),
                    recovered.checkpoint(),
                    &next,
                );
            }
            self.archive_after_commit(repository, authority, next.state().outcome().is_some());
            self.notify_game(original.basis.game_id, next.basis().revision.get());
        }
        Ok(committed)
    }
    pub(super) fn command_after_original(
        &self,
        repository: &NativeSourceRepository,
        authority: NativePlayerAuthority<'_>,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
        step: Option<CastStep<'_>>,
        skip_original_lookup: bool,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        match self.prepare_and_commit(
            repository,
            authority,
            owner,
            original,
            step,
            skip_original_lookup,
        ) {
            Ok(response) => Ok(response),
            Err(error) => {
                // A competing/uncertain commit must remain recoverable even if
                // today's native source or Store is no longer usable.
                match authority.original(repository, original) {
                    Ok(Some(response)) => Ok(response),
                    _ => Err(error),
                }
            }
        }
    }
    fn prepare_and_commit(
        &self,
        repository: &NativeSourceRepository,
        authority: NativePlayerAuthority<'_>,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
        step: Option<CastStep<'_>>,
        skip_original_lookup: bool,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        original.validate().map_err(|_| invalid())?;
        if !authority.valid()? {
            return Err(invalid());
        }
        let current = authority.basis();
        if original.basis.game_id != current.game_id
            || original.basis.context_id != current.context_id
            || original.basis.epoch != current.epoch
            || original.basis.revision > current.revision
        {
            return Ok(refusal("basis", "invalid"));
        }
        if original.basis != current || !authority.active() {
            return authority.stale(repository, original);
        }
        #[cfg(test)]
        if let Some(hook) = &self.before_command_recovery {
            hook(repository);
        }
        let Some(recovered) = repository.recover_owned_history_cached(
            original.basis.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            owner,
            &self.checkpoints,
        )?
        else {
            return Ok(refusal("game", "unavailable"));
        };
        if !authority.matches_source(&recovered) {
            // SQL observes the actual current lineage and owns the stale receipt.
            return authority.stale_after_observation(repository, original);
        }
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
        let metadata = NativeProjectionMetadata {
            through_event_sequence: recovered.source().last_event_sequence().clone(),
            deadline_at: None,
            disclosure: NativeDisclosure::LiveParticipant,
        };
        let issued = authority.issue_cached(
            repository,
            &self.store,
            &recovered,
            &metadata,
            &display,
            Some((&self.views, self.programs.identity().hex())),
        )?;
        #[cfg(debug_assertions)]
        if matches!(
            original.action,
            crate::player_wire::PlayerAction::Developer { .. }
        ) {
            let snapshot = issued.view().snapshot();
            if !matches!(authority, NativePlayerAuthority::Human(..))
                || !snapshot.decisions.is_empty()
                || !issued
                    .view()
                    .scope()
                    .source
                    .execution()
                    .window()
                    .has_priority(issued.view().scope().binding.actor)
            {
                return Ok(refusal("action", "not permitted"));
            }
        }
        let proposal;
        let encoded;
        let (bytes, expected) = if let Some(step) = &step {
            step.verify(issued.view().scope(), original)
                .map_err(|error| NativeSourceError(Failure::Input(error)))?
        } else {
            proposal = match issued.view().scope().propose(original) {
                Ok(proposal) => proposal,
                Err(error) => {
                    let Some(rejection) = RuleRejection::from_bridge(&error) else {
                        return Err(NativeSourceError(Failure::Bridge(error)));
                    };
                    #[cfg(test)]
                    self.observe_delivery(TestDeliveryStage::CommandReject, repository, &recovered);
                    return repository
                        .reject_player(authority, &recovered, &issued, original, &rejection);
                }
            };
            encoded = issued
                .view()
                .scope()
                .encode_input(&proposal)
                .map_err(|error| NativeSourceError(Failure::Input(error)))?;
            (encoded.as_slice(), proposal.candidate())
        };
        let input = self
            .store
            .retain_new(
                original.basis.game_id,
                original.basis.context_id,
                NativeArtifactRole::Input,
                bytes,
            )
            .map_err(|error| NativeSourceError(Failure::Artifact(error)))?;
        let next = recovered
            .checkpoint()
            .append(
                &self.store,
                input,
                NativeCheckpointInput::Player,
                authority.viewer(),
            )
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        if next.candidate() != expected {
            return Err(invalid());
        }
        let event_proof = next
            .prepare_activity_event()
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let results_proof = next
            .prepare_activity_results()
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        // Retain the three independent post-append artifacts concurrently; each
        // still performs authenticated exact-byte SHA-256 readback verification.
        let (state_res, event_res, results_res) = std::thread::scope(|scope| {
            let store = &self.store;
            let state_handle = scope.spawn(|| next.retain_new(store));
            let event_handle = scope.spawn(|| event_proof.retain_new(store));
            let results_res = results_proof.retain_new(store);
            let state_res = state_handle
                .join()
                .map_err(|_| NativeCheckpointError::Invalid)
                .and_then(|res| res);
            let event_res = event_handle
                .join()
                .map_err(|_| NativeCheckpointError::Invalid)
                .and_then(|res| res);
            (state_res, event_res, results_res)
        });
        state_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        event_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        results_res.map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let candidate = recovered.prepare_activity_candidate(&next)?;
        #[cfg(test)]
        self.observe_delivery(TestDeliveryStage::CommandCommit, repository, &recovered);
        let committed = repository.commit_player(
            &self.store,
            NativePlayerCommit {
                authority,
                recovered: &recovered,
                issued: &issued,
                original,
                next: &next,
                candidate: &candidate,
                skip_original_lookup,
            },
        )?;
        if matches!(committed, ApiResponse::Success { .. }) {
            let next_evidence = match recovered.history_evidence() {
                NativeHistoryEvidence::HistoricalUnqualified => {
                    NativeHistoryEvidence::HistoricalUnqualified
                }
                _ => NativeHistoryEvidence::ActivityTransitionsV1,
            };
            if let Ok(next_seq) = recovered
                .source()
                .last_event_sequence()
                .checked_add(&crate::amount::Amount::from(1))
            {
                self.record_movement_step(
                    original.basis.game_id,
                    original.basis.context_id,
                    recovered.source().last_event_sequence().clone(),
                    next_seq.clone(),
                    recovered.checkpoint(),
                    &next,
                );
                self.checkpoints.record(
                    original.basis.game_id,
                    recovered.checkpoint().initial_reference().as_str(),
                    self.programs.identity().hex(),
                    next.clone(),
                    Some((next_evidence, next_seq)),
                );
                if next.state().outcome().is_some() {
                    self.views.evict_game(original.basis.game_id);
                }
            }
            // A refill is a separate revision. Never insert it between a tap
            // and the cast that already passed validation for that revision.
            if step.is_none_or(|step| step.last)
                && next.state().outcome().is_none()
                && next
                    .state()
                    .entropy()
                    .is_some_and(|tape| tape.needs_refill(ENTROPY_REFILL_THRESHOLD))
                && let Err(err) = self.refill_entropy_best_effort(
                    repository,
                    owner,
                    authority.viewer(),
                    original.basis.game_id,
                )
            {
                tracing::warn!(
                    game_id = %original.basis.game_id,
                    error = %err,
                    "best-effort mid-game entropy refill failed"
                );
            }
            if matches!(authority, NativePlayerAuthority::Human(..)) {
                anti_rope::account_human_action_turn_clock_best_effort(
                    repository,
                    original.basis.game_id,
                    authority.viewer(),
                    recovered.checkpoint(),
                    &next,
                );
            }
            self.archive_after_commit(repository, authority, next.state().outcome().is_some());
            self.notify_game(original.basis.game_id, next.basis().revision.get());
        }
        Ok(committed)
    }

    pub(super) fn refill_entropy_best_effort(
        &self,
        repository: &NativeSourceRepository,
        owner: &NativeHostOwner,
        viewer: Uuid,
        game_id: Uuid,
    ) -> Result<(), NativeSourceError> {
        let Some(latest) = repository.recover_owned_history_cached(
            game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            owner,
            &self.checkpoints,
        )?
        else {
            return Ok(());
        };
        if latest.checkpoint().state().outcome().is_some()
            || !latest
                .checkpoint()
                .state()
                .entropy()
                .is_some_and(|tape| tape.needs_refill(ENTROPY_REFILL_THRESHOLD))
        {
            return Ok(());
        }
        let binding = latest
            .checkpoint()
            .binding(viewer)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let scope = NativeScope::new(latest.checkpoint().state(), binding)
            .map_err(|error| NativeSourceError(Failure::Bridge(error)))?;
        let mut seed = [0u8; 32];
        seed[..16].copy_from_slice(Uuid::new_v4().as_bytes());
        seed[16..].copy_from_slice(Uuid::new_v4().as_bytes());
        let words =
            crate::shuffle_proof::derive_entropy_words(game_id, &seed, ENTROPY_REFILL_WORDS);
        let prepared = scope
            .prepare_entropy(words)
            .map_err(|error| NativeSourceError(Failure::Input(error)))?;
        let input = self
            .store
            .retain(
                latest.checkpoint().basis().game_id,
                latest.checkpoint().basis().context_id,
                NativeArtifactRole::Input,
                prepared.record(),
            )
            .map_err(|error| NativeSourceError(Failure::Artifact(error)))?;
        let next = latest
            .checkpoint()
            .append(&self.store, input, NativeCheckpointInput::Entropy, viewer)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        if next.candidate() != prepared.candidate() {
            return Err(invalid());
        }
        next.retain(&self.store)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        next.prepare_activity_event()
            .and_then(|proof| proof.retain(&self.store))
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        next.prepare_activity_results()
            .and_then(|proof| proof.retain(&self.store))
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        let candidate = latest.prepare_activity_candidate(&next)?;
        let request_id = Uuid::new_v4();
        let sys_original = NativeSystemOriginal::prepare_entropy(request_id, &latest, &next)?;
        repository.commit_entropy(
            &self.store,
            &latest,
            request_id,
            &next,
            &candidate,
            &sys_original,
        )?;
        let next_evidence = match latest.history_evidence() {
            NativeHistoryEvidence::HistoricalUnqualified => {
                NativeHistoryEvidence::HistoricalUnqualified
            }
            _ => NativeHistoryEvidence::ActivityTransitionsV1,
        };
        if let Ok(next_seq) = latest
            .source()
            .last_event_sequence()
            .checked_add(&crate::amount::Amount::from(1))
        {
            self.record_movement_step(
                game_id,
                latest.checkpoint().basis().context_id,
                latest.source().last_event_sequence().clone(),
                next_seq.clone(),
                latest.checkpoint(),
                &next,
            );
            self.checkpoints.record(
                game_id,
                latest.checkpoint().initial_reference().as_str(),
                self.programs.identity().hex(),
                next,
                Some((next_evidence, next_seq)),
            );
        }
        Ok(())
    }
}
