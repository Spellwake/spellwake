//! Possessed-controller live View composition, with final local and SQL refresh.
use super::*;
use crate::{
    ai_runtime::{PriorityAffordances, SeatKnowledgeView},
    controller_possession::{ControllerSecretStore, PossessedController},
    player_wire::{PlayerAction, PlayerCommand, PlayerCommandAck, PlayerSnapshot},
};

/// Live controller View together with verified priority affordances (legal land plays,
/// mana sources, castable spells, and activatable abilities) and durable seat-scoped
/// revealed-card knowledge computed on the exact same scope.
pub struct NativeControllerSnapshot {
    pub snapshot: Box<PlayerSnapshot>,
    pub basic_actions: Vec<PlayerAction>,
    pub affordances: PriorityAffordances,
    pub knowledge: Box<SeatKnowledgeView>,
}

/// Outcome of Stage-1 lightweight AI preview and optional in-memory legal-surface fast-pass gate.
pub(crate) enum ControllerStepPreview {
    /// Acting seat has no pending decisions and zero verified legal non-pass plays;
    /// safe to commit `Pass` viewlessly without uploading or publishing a View.
    FastPass(Box<PlayerSnapshot>),
    /// Acting seat needs model wake-up, opening hand choice, bot-only concede, or delegated pass.
    Active(Box<PlayerSnapshot>, ActingViewSource),
}

/// Outcome of a controller view read that also returns verified basic affordances.
pub enum NativeControllerViewOutcome {
    Snapshot(NativeControllerSnapshot),
    Unavailable,
    Stale,
}

/// Outcome of a strictly read-only AI worker dry-run probe against `NativeGameRuntime`.
pub enum NativeProbeOutcome {
    Results(Vec<crate::ai_runtime::worker_provider::AiWorkerProbeResult>),
    NotFound,
    StaleBasis,
}

/// Outcome of a strictly read-only seat-scoped screenshot projection for an AI seat.
pub enum NativeScreenshotViewOutcome {
    View {
        snapshot: Box<PlayerSnapshot>,
        knowledge: Box<SeatKnowledgeView>,
    },
    NotFound,
    StaleBasis,
}

/// Dry-run each candidate `PlayerAction` against a read-only `NativeScope` without
/// mutating game state, retaining artifacts, or writing to any journal.
/// # Errors
/// Returns host resource errors instead of marking those candidates illegal.
pub fn probe_candidates_on_scope(
    scope: &NativeScope<'_>,
    candidates: &[PlayerAction],
) -> Result<Vec<crate::ai_runtime::worker_provider::AiWorkerProbeResult>, NativeBridgeError> {
    candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            let index = u32::try_from(index).unwrap_or(u32::MAX);
            let command = PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: scope.basis().clone(),
                action: candidate.clone(),
            };
            Ok(match scope.propose(&command) {
                Err(error) if error.probe_unavailable() => return Err(error),
                Ok(_prepared) => crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                    index,
                    legal: true,
                    reason: None,
                },
                Err(error) => crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                    index,
                    legal: false,
                    reason: Some(probe_rejection_reason(&error)),
                },
            })
        })
        .collect()
}

fn probe_rejection_reason(error: &NativeBridgeError) -> String {
    if let Some(rejection) = super::super::rule_rejection::RuleRejection::from_bridge(error)
        && let Some((field, reason)) = rejection.errors().iter().next()
    {
        return format!("{field}: {reason}");
    }
    error.to_string()
}

/// Cheap cached check of which seat (if any) currently holds priority or a required
/// decision, so the AI driver avoids projecting full views for idle bot seats.
pub enum NativeActingSeat {
    Terminal,
    Seat(Uuid),
    Blocked,
    Unavailable,
}

/// A single-use observation, never a grant. The driver can transfer this cut
/// to one view request but cannot inspect, clone or publish its private state.
pub(crate) struct ActingViewSource<T = RecoveredNativeGame> {
    seat: Uuid,
    cut: Box<T>,
}

/// A changed grant must not redirect an observed cut to a different seat.
/// Both paths enter the same source and binding checks before projection.
fn with_controller_source<T>(
    viewer: Uuid,
    observed: Option<ActingViewSource<T>>,
    recover: impl FnOnce() -> Result<Option<T>, NativeSourceError>,
    issue: impl FnOnce(&T) -> Result<NativeControllerViewOutcome, NativeSourceError>,
) -> Result<NativeControllerViewOutcome, NativeSourceError> {
    if let Some(source) = observed {
        if source.seat != viewer {
            return Ok(NativeControllerViewOutcome::Stale);
        }
        return issue(&source.cut);
    }
    match recover()? {
        Some(cut) => issue(&cut),
        None => Ok(NativeControllerViewOutcome::Unavailable),
    }
}

impl NativeGameRuntime {
    /// Inspect the cached checkpoint for `game_id` to identify the single seat (if any)
    /// that currently needs to act, without projecting views or writing Storage artifacts.
    pub fn acting_seat(
        &self,
        repository: &NativeSourceRepository,
        game_id: Uuid,
    ) -> Result<NativeActingSeat, NativeSourceError> {
        self.acting_seat_for_step(repository, game_id)
            .map(|(seat, _)| seat)
    }

    /// Keep the verified cut only for the seat identified by this driver step.
    pub(crate) fn acting_seat_for_step(
        &self,
        repository: &NativeSourceRepository,
        game_id: Uuid,
    ) -> Result<(NativeActingSeat, Option<ActingViewSource>), NativeSourceError> {
        let Some(recovered) = repository.recover_cached(
            game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            &self.checkpoints,
        )?
        else {
            return Ok((NativeActingSeat::Unavailable, None));
        };
        let checkpoint = recovered.checkpoint();
        let Some((first_seat, _, _)) = recovered.source().controllers().next() else {
            return Ok((NativeActingSeat::Unavailable, None));
        };
        let binding = checkpoint
            .binding(first_seat)
            .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
        match crate::native_game::clocks::waiting(checkpoint.state(), &binding) {
            Ok(crate::native_game::clocks::Waiting::Terminal) => {
                Ok((NativeActingSeat::Terminal, None))
            }
            Ok(
                crate::native_game::clocks::Waiting::Decision(seat)
                | crate::native_game::clocks::Waiting::Priority(seat),
            ) => Ok((
                NativeActingSeat::Seat(seat),
                Some(ActingViewSource {
                    seat,
                    cut: Box::new(recovered),
                }),
            )),
            Ok(crate::native_game::clocks::Waiting::Blocked) => {
                Ok((NativeActingSeat::Blocked, None))
            }
            Err(_) => Ok((NativeActingSeat::Unavailable, None)),
        }
    }

    /// Check whether a seat has already been eliminated (e.g. conceded or lost
    /// in a multiplayer pod) using the shared verified checkpoint cache.
    pub(crate) fn is_seat_eliminated(
        &self,
        repository: &NativeSourceRepository,
        game_id: Uuid,
        seat_id: Uuid,
    ) -> Option<bool> {
        let recovered = repository
            .recover_cached(
                game_id,
                &self.store,
                &self.programs,
                self.recovery.clone(),
                &self.checkpoints,
            )
            .ok()??;
        let checkpoint = recovered.checkpoint();
        let binding = checkpoint.binding(seat_id).ok()?;
        let native = binding.actor();
        let state = checkpoint.state();
        let eliminated = !state.execution().window().participants().contains(&native)
            || state
                .conclusion()
                .is_some_and(|c| c.losing_players().any(|s| s == native));
        Some(eliminated)
    }

    /// Compose a seat-filtered live player View using actual local possession and the
    /// shared verified checkpoint cache.
    /// Current SQL authority/source are refreshed after all recovery, issuance
    /// and projection work, including error paths. No full replay is authorized.
    /// # Errors
    /// Returns safe source/runtime/artifact errors only while authority and source
    /// still agree. Changed authority/source never delivers the composed snapshot.
    pub fn controller_view(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        request: &PlayerViewRequest,
    ) -> Result<NativeViewOutcome, NativeSourceError> {
        match self.controller_view_inner(repository, secrets, proof, request, false, None)? {
            NativeControllerViewOutcome::Snapshot(view) => {
                Ok(NativeViewOutcome::Snapshot(view.snapshot))
            }
            NativeControllerViewOutcome::Unavailable => Ok(NativeViewOutcome::Unavailable),
            NativeControllerViewOutcome::Stale => Ok(NativeViewOutcome::Stale),
        }
    }

    /// Compose a seat-filtered live player View along with verified own basic land and
    /// mana affordances for AI decision-making.
    /// # Errors
    /// Returns safe source/runtime/artifact errors only while authority and source
    /// still agree.
    pub fn controller_view_with_actions(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        request: &PlayerViewRequest,
    ) -> Result<NativeControllerViewOutcome, NativeSourceError> {
        self.controller_view_for_step(repository, secrets, proof, request, None)
    }

    /// Lightweight in-memory snapshot preview for AI scheduler evaluation before any
    /// legal-surface probing, Storage View upload, or `publish_native_view_source` RPC.
    /// Stage-1 lightweight preview for AI scheduler & zero-play fast-pass gating.
    ///
    /// Projects an in-memory `PlayerSnapshot` (ZERO View Storage upload, ZERO
    /// `publish_native_view_source` DB RPC). If the seat holds priority with no
    /// pending decisions and `should_skip_probe(&snapshot)` is `false`, probes
    /// `legal_surface::probe_legal_surface` directly in RAM on the same `NativeScope`:
    /// - Zero legal non-pass plays -> returns `ControllerStepPreview::FastPass` so the
    ///   driver commits `Pass` viewlessly without ever uploading or publishing a View.
    /// - At least one legal non-pass play (or skipped probe) -> returns
    ///   `ControllerStepPreview::Active` with the exact `ActingViewSource` cut so Stage 2
    ///   proceeds to `controller_view_for_step` without re-recovering.
    pub(crate) fn controller_step_preview(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        request: &PlayerViewRequest,
        observed: Option<ActingViewSource>,
        should_skip_probe: impl FnOnce(&PlayerSnapshot) -> bool,
    ) -> Result<Option<ControllerStepPreview>, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let access = match repository.controller_access(
            secrets,
            proof,
            request.game_id,
            request.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => return Ok(None),
        };
        let cut = match observed {
            Some(source) if source.seat == access.viewer_seat_id() => source,
            Some(_) => return Ok(None),
            None => {
                let Some(recovered) = repository.recover_cached(
                    request.game_id,
                    &self.store,
                    &self.programs,
                    self.recovery.clone(),
                    &self.checkpoints,
                )?
                else {
                    return Ok(None);
                };
                ActingViewSource {
                    seat: access.viewer_seat_id(),
                    cut: Box::new(recovered),
                }
            }
        };
        if !access.matches_source(&cut.cut) {
            return Ok(None);
        }
        let provenance = cut.cut.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|e| NativeSourceError(Failure::Initial(e)))?;
        let binding = access.bind(&cut.cut)?;
        let mut scope = NativeScope::new(cut.cut.checkpoint().state(), binding)
            .map_err(|e| NativeSourceError(Failure::Bridge(e)))?;
        let metadata = NativeProjectionMetadata {
            through_event_sequence: cut.cut.source().last_event_sequence().clone(),
            deadline_at: None,
            disclosure: NativeDisclosure::LiveParticipant,
        };
        let snapshot = scope
            .project_lightweight(&metadata, &display)
            .map_err(|_| invalid())?;
        let acting = !snapshot.decisions.is_empty()
            || snapshot
                .turn
                .as_ref()
                .is_some_and(|t| t.priority_seat_ids.contains(&snapshot.viewer_seat_id));
        if !acting {
            return Ok(None);
        }
        if snapshot.decisions.is_empty() && !should_skip_probe(&snapshot) {
            let surface = crate::native_game::legal_surface::probe_legal_surface(&scope, &snapshot)
                .map_err(|error| NativeSourceError(Failure::Bridge(error)))?;
            if !surface.has_any_legal_non_pass {
                return Ok(Some(ControllerStepPreview::FastPass(Box::new(snapshot))));
            }
        }
        Ok(Some(ControllerStepPreview::Active(Box::new(snapshot), cut)))
    }

    /// Lightweight in-memory snapshot projection for a possessed AI controller with
    /// ZERO Storage View upload and ZERO `publish_native_view_source` DB RPC.
    ///
    /// Used after an accepted AI move to compute the pass-delegation `StateSummary`
    /// baseline without paying a redundant Storage round-trip.
    pub(crate) fn controller_lightweight_snapshot(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        request: &PlayerViewRequest,
    ) -> Result<Option<PlayerSnapshot>, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let access = match repository.controller_access(
            secrets,
            proof,
            request.game_id,
            request.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => return Ok(None),
        };
        let Some(recovered) = repository.recover_cached(
            request.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            &self.checkpoints,
        )?
        else {
            return Ok(None);
        };
        if !access.matches_source(&recovered) {
            return Ok(None);
        }
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|e| NativeSourceError(Failure::Initial(e)))?;
        let binding = access.bind(&recovered)?;
        let mut scope = NativeScope::new(recovered.checkpoint().state(), binding)
            .map_err(|e| NativeSourceError(Failure::Bridge(e)))?;
        let metadata = NativeProjectionMetadata {
            through_event_sequence: recovered.source().last_event_sequence().clone(),
            deadline_at: None,
            disclosure: NativeDisclosure::LiveParticipant,
        };
        let snapshot = scope
            .project_lightweight(&metadata, &display)
            .map_err(|_| invalid())?;
        Ok(Some(snapshot))
    }

    /// Consume the acting-seat observation once. Possession and SQL authority
    /// are still checked both before issuance and before returning the view.
    pub(crate) fn controller_view_for_step(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        request: &PlayerViewRequest,
        observed: Option<ActingViewSource>,
    ) -> Result<NativeControllerViewOutcome, NativeSourceError> {
        self.controller_view_inner(repository, secrets, proof, request, true, observed)
    }

    fn controller_view_inner(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        request: &PlayerViewRequest,
        include_basic_actions: bool,
        observed: Option<ActingViewSource>,
    ) -> Result<NativeControllerViewOutcome, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let access = match repository.controller_access(
            secrets,
            proof,
            request.game_id,
            request.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => {
                return Ok(NativeControllerViewOutcome::Unavailable);
            }
        };
        let issue = |recovered: &RecoveredNativeGame| {
            if !access.matches_source(recovered) {
                return Ok(NativeControllerViewOutcome::Stale);
            }
            let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
            let display = NativeImmutableDisplay::new(&self.programs, provenance)
                .map_err(|e| NativeSourceError(Failure::Initial(e)))?;
            let metadata = NativeProjectionMetadata {
                through_event_sequence: recovered.source().last_event_sequence().clone(),
                deadline_at: None,
                disclosure: NativeDisclosure::LiveParticipant,
            };
            #[cfg(test)]
            self.observe_delivery(TestDeliveryStage::Issue, repository, recovered);
            let issued = repository.issue_controller_view_cached(
                &self.store,
                &access,
                proof,
                recovered,
                &metadata,
                &display,
                Some((&self.views, self.programs.identity().hex())),
            )?;
            // Reuse the authoritative LegalActionSurface already computed during view
            // projection (`populate_cast_offers`) — zero duplicate probing on the same scope.
            let affordances = if include_basic_actions {
                issued
                    .view()
                    .legal_surface()
                    .map(PriorityAffordances::from_legal_surface)
                    .unwrap_or_default()
            } else {
                PriorityAffordances::default()
            };
            let knowledge = recovered.checkpoint().seat_knowledge(
                issued.view().snapshot().viewer_seat_id,
                &display,
                Some(issued.view().scope()),
                issued.view().snapshot(),
            );
            let basic_actions = affordances.basic_actions.clone();
            let snapshot = issued.into_snapshot();
            #[cfg(test)]
            self.observe_delivery(TestDeliveryStage::Refresh, repository, recovered);
            Ok(NativeControllerViewOutcome::Snapshot(
                NativeControllerSnapshot {
                    snapshot: Box::new(snapshot),
                    basic_actions,
                    affordances,
                    knowledge: Box::new(knowledge),
                },
            ))
        };
        let composed = with_controller_source(
            access.viewer_seat_id(),
            observed,
            || {
                repository.recover_cached(
                    request.game_id,
                    &self.store,
                    &self.programs,
                    self.recovery.clone(),
                    &self.checkpoints,
                )
            },
            issue,
        );
        match repository.controller_access(secrets, proof, request.game_id, request.context_id)? {
            NativeControllerAccessOutcome::Unavailable => {
                Ok(NativeControllerViewOutcome::Unavailable)
            }
            NativeControllerAccessOutcome::Granted(current)
                if !access.same_delivery_source(&current)
                    && !access.same_except_publication(&current) =>
            {
                Ok(NativeControllerViewOutcome::Stale)
            }
            NativeControllerAccessOutcome::Granted(_) => composed,
        }
    }
}

impl NativeGameRuntime {
    /// Execute one original controller intent using the shared actual player pipeline.
    /// Original recovery precedes access/native work. Late local revocation can
    /// suppress delivery after a remote commit; valid replacement authority can
    /// recover the same seat-original without repeating the move.
    /// # Errors
    /// Returns safe source/runtime failures; no arbitrary prepared input or
    /// fabricated permanent native rejection is accepted.
    pub fn controller_command(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        #[cfg(debug_assertions)]
        if matches!(original.action, PlayerAction::Developer { .. }) {
            return Err(invalid());
        }
        if let Some(response) = repository.controller_original(secrets, proof, original)? {
            return Ok(response);
        }
        let access = match repository.controller_access(
            secrets,
            proof,
            original.basis.game_id,
            original.basis.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => {
                return Ok(ApiResponse::Fail {
                    data: std::collections::BTreeMap::from([(
                        "actor".to_owned(),
                        "unavailable".to_owned(),
                    )]),
                });
            }
        };
        self.command_after_original(
            repository,
            super::super::command::NativePlayerAuthority::Controller(secrets, proof, &access),
            owner,
            original,
            None,
            false,
        )
    }

    /// Execute a freshly minted internal controller command (`Uuid::new_v4()` request_id)
    /// without redundant pre-commit `read_native_controller_receipts` RPCs. Error recovery
    /// in `command_after_original` and SQL idempotency remain intact.
    /// # Errors
    /// Returns safe source/runtime failures; no arbitrary prepared input is accepted.
    pub fn controller_command_fresh(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        #[cfg(debug_assertions)]
        if matches!(original.action, PlayerAction::Developer { .. }) {
            return Err(invalid());
        }
        let access = match repository.controller_access(
            secrets,
            proof,
            original.basis.game_id,
            original.basis.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => {
                return Ok(ApiResponse::Fail {
                    data: std::collections::BTreeMap::from([(
                        "actor".to_owned(),
                        "unavailable".to_owned(),
                    )]),
                });
            }
        };
        self.command_after_original(
            repository,
            super::super::command::NativePlayerAuthority::Controller(secrets, proof, &access),
            owner,
            original,
            None,
            true,
        )
    }

    /// Viewless controller commit fast path strictly for handle-free `Pass` and `Concede`
    /// commands (zero View projection, Storage View upload, or `publish_native_view_source`).
    pub fn controller_command_viewless(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        let access = match repository.controller_access(
            secrets,
            proof,
            original.basis.game_id,
            original.basis.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => {
                return Ok(ApiResponse::Fail {
                    data: std::collections::BTreeMap::from([(
                        "actor".to_owned(),
                        "unavailable".to_owned(),
                    )]),
                });
            }
        };
        self.command_viewless_pass_or_concede(
            repository,
            super::super::command::NativePlayerAuthority::Controller(secrets, proof, &access),
            owner,
            original,
        )
    }

    /// Atomically pre-validate a mana-and-cast batch (0..=32 mana activations followed by
    /// one cast) against the current owned checkpoint before committing each validated step.
    /// If any step in the batch is illegal, zero mana activations are committed.
    /// # Errors
    /// Returns safe source/runtime failures. Rule/batch rejections return `ApiResponse::Fail`.
    pub fn controller_cast_batch(
        &self,
        repository: &NativeSourceRepository,
        secrets: &ControllerSecretStore,
        proof: &PossessedController,
        owner: &NativeHostOwner,
        originals: &[PlayerCommand],
    ) -> Result<ApiResponse<PlayerCommandAck>, NativeSourceError> {
        let Some(first) = originals.first() else {
            return Ok(ApiResponse::Fail {
                data: std::collections::BTreeMap::from([(
                    "batch".to_owned(),
                    "invalid mana-and-cast batch".to_owned(),
                )]),
            });
        };
        let access = match repository.controller_access(
            secrets,
            proof,
            first.basis.game_id,
            first.basis.context_id,
        )? {
            NativeControllerAccessOutcome::Granted(access) => access,
            NativeControllerAccessOutcome::Unavailable => {
                return Ok(ApiResponse::Fail {
                    data: std::collections::BTreeMap::from([(
                        "actor".to_owned(),
                        "unavailable".to_owned(),
                    )]),
                });
            }
        };
        self.player_cast_batch(
            repository,
            super::super::command::NativePlayerAuthority::Controller(secrets, proof, &access),
            owner,
            originals,
        )
    }

    /// Strictly read-only dry-run probe of candidate `PlayerAction`s for an AI seat
    /// against the authoritative `NativeGameRuntime` rules engine.
    ///
    /// Performs zero state mutations, zero journal writes, zero view publication,
    /// and never accesses or exposes controller secrets.
    ///
    /// # Errors
    /// Returns `NativeSourceError` if authoritative source recovery or artifact loading fails.
    pub fn probe_candidates(
        &self,
        repository: &NativeSourceRepository,
        request: &crate::ai_runtime::worker_provider::AiWorkerProbeRequest,
    ) -> Result<NativeProbeOutcome, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let Some(recovered) = repository.recover_cached(
            request.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            &self.checkpoints,
        )?
        else {
            return Ok(NativeProbeOutcome::NotFound);
        };
        let is_ai_seat = recovered
            .source()
            .controllers()
            .any(|(seat_id, _, kind)| seat_id == request.seat_id && kind == ControllerKind::Ai);
        if !is_ai_seat {
            return Ok(NativeProbeOutcome::NotFound);
        }
        let (game_phase, match_phase) = recovered.source().phases();
        if game_phase != GamePhase::Active
            || match_phase != MatchPhase::Active
            || *recovered.checkpoint().basis() != request.basis
        {
            return Ok(NativeProbeOutcome::StaleBasis);
        }
        let binding = recovered
            .checkpoint()
            .binding(request.seat_id)
            .map_err(|e| NativeSourceError(Failure::Checkpoint(e)))?;
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|e| NativeSourceError(Failure::Initial(e)))?;
        let results = if let Some(view) = repository.read_existing_live_view(
            &self.store,
            binding.clone(),
            &recovered,
            &display,
        )? {
            probe_candidates_on_scope(view.scope(), &request.candidates)
        } else {
            let scope = NativeScope::new(recovered.checkpoint().state(), binding)
                .map_err(|e| NativeSourceError(Failure::Bridge(e)))?;
            probe_candidates_on_scope(&scope, &request.candidates)
        }
        .map_err(|error| NativeSourceError(Failure::Bridge(error)))?;
        Ok(NativeProbeOutcome::Results(results))
    }

    /// Strictly read-only dry-run probe accepting raw JSON candidates with either compact
    /// Dynamic Worker handles (`"h1"`, `"b1"`, `"opp"`, `"cast-batch"`) or native `n1.*`
    /// handles. Translates compact handles via the exact same `HandleCodec` as `compact_state`.
    /// # Errors
    /// Returns `NativeSourceError` if authoritative source recovery or artifact loading fails.
    pub fn probe_candidates_json(
        &self,
        repository: &NativeSourceRepository,
        request: &crate::ai_runtime::worker_provider::AiWorkerRawProbeRequest,
    ) -> Result<NativeProbeOutcome, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let Some(recovered) = repository.recover_cached(
            request.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            &self.checkpoints,
        )?
        else {
            return Ok(NativeProbeOutcome::NotFound);
        };
        let is_ai_seat = recovered
            .source()
            .controllers()
            .any(|(seat_id, _, kind)| seat_id == request.seat_id && kind == ControllerKind::Ai);
        if !is_ai_seat {
            return Ok(NativeProbeOutcome::NotFound);
        }
        let (game_phase, match_phase) = recovered.source().phases();
        if game_phase != GamePhase::Active
            || match_phase != MatchPhase::Active
            || *recovered.checkpoint().basis() != request.basis
        {
            return Ok(NativeProbeOutcome::StaleBasis);
        }
        let binding = recovered
            .checkpoint()
            .binding(request.seat_id)
            .map_err(|e| NativeSourceError(Failure::Checkpoint(e)))?;
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|e| NativeSourceError(Failure::Initial(e)))?;

        let probe_with_codec = |scope: &NativeScope<'_>, snapshot: &PlayerSnapshot| {
            let codec = crate::ai_runtime::compact::compact_prompt_with_knowledge(
                snapshot,
                &PriorityAffordances::default(),
                None,
                &[],
                None,
            )
            .map(|(_, codec)| codec)
            .ok();
            request
                .candidates
                .iter()
                .enumerate()
                .map(|(index, raw)| {
                    let index = u32::try_from(index).unwrap_or(u32::MAX);
                    let plan = if let Some(codec) = codec.as_ref() {
                        codec.expand_probe_candidate(raw)
                    } else {
                        serde_json::from_value::<PlayerAction>(raw.clone())
                            .map(crate::ai_runtime::compact::ProbeCandidatePlan::Single)
                            .map_err(|e| {
                                crate::ai_runtime::compact::CompactError::InvalidNativeCommand(
                                    e.to_string(),
                                )
                            })
                    };
                    Ok(match plan {
                        Ok(crate::ai_runtime::compact::ProbeCandidatePlan::Single(action)) => {
                            let command = PlayerCommand {
                                request_id: Uuid::new_v4(),
                                basis: scope.basis().clone(),
                                action,
                            };
                            if command.validate().is_err() {
                                return Ok(
                                    crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                                        index,
                                        legal: false,
                                        reason: Some("invalid candidate action".to_owned()),
                                    },
                                );
                            }
                            match scope.propose(&command) {
                                Err(error) if error.probe_unavailable() => return Err(error),
                                Ok(_) => crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                                    index,
                                    legal: true,
                                    reason: None,
                                },
                                Err(error) => {
                                    crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                                        index,
                                        legal: false,
                                        reason: Some(probe_rejection_reason(&error)),
                                    }
                                }
                            }
                        }
                        Ok(crate::ai_runtime::compact::ProbeCandidatePlan::CastBatch {
                            taps,
                            cast,
                        }) => {
                            let legal = !scope.probe_cast_candidates(&taps, &[cast])?.is_empty();
                            crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                                index,
                                legal,
                                reason: (!legal)
                                    .then(|| "cast-batch rejected by rules engine".to_owned()),
                            }
                        }
                        Err(err) => crate::ai_runtime::worker_provider::AiWorkerProbeResult {
                            index,
                            legal: false,
                            reason: Some(err.to_string()),
                        },
                    })
                })
                .collect::<Result<Vec<_>, NativeBridgeError>>()
        };

        let results = if let Some(view) = repository.read_existing_live_view(
            &self.store,
            binding.clone(),
            &recovered,
            &display,
        )? {
            probe_with_codec(view.scope(), view.snapshot())
        } else {
            let mut scope = NativeScope::new(recovered.checkpoint().state(), binding)
                .map_err(|e| NativeSourceError(Failure::Bridge(e)))?;
            let metadata = NativeProjectionMetadata {
                through_event_sequence: recovered.source().last_event_sequence().clone(),
                deadline_at: None,
                disclosure: NativeDisclosure::LiveParticipant,
            };
            let snapshot = scope
                .project_lightweight(&metadata, &display)
                .map_err(|_| invalid())?;
            probe_with_codec(&scope, &snapshot)
        }
        .map_err(|error| NativeSourceError(Failure::Bridge(error)))?;
        Ok(NativeProbeOutcome::Results(results))
    }

    /// Strictly read-only seat-scoped projection (`PlayerSnapshot` + `SeatKnowledgeView`)
    /// for rendering an AI player-perspective screenshot.
    ///
    /// Enforces `ControllerKind::Ai` on `seat_id`, projects strictly what that seat is
    /// permitted to see (zero hidden opponent hand or library leakage), and performs zero
    /// state mutations, zero journal writes, and zero view publication.
    ///
    /// # Errors
    /// Returns `NativeSourceError` if authoritative source recovery or artifact loading fails.
    pub fn screenshot_view_for_seat(
        &self,
        repository: &NativeSourceRepository,
        game_id: Uuid,
        seat_id: Uuid,
        basis: Option<&crate::player_wire::PlayerBasis>,
    ) -> Result<NativeScreenshotViewOutcome, NativeSourceError> {
        if game_id.is_nil() || seat_id.is_nil() {
            return Err(invalid());
        }
        let Some(recovered) = repository.recover_cached(
            game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            &self.checkpoints,
        )?
        else {
            return Ok(NativeScreenshotViewOutcome::NotFound);
        };
        let is_ai_seat = recovered
            .source()
            .controllers()
            .any(|(sid, _, kind)| sid == seat_id && kind == ControllerKind::Ai);
        if !is_ai_seat {
            return Ok(NativeScreenshotViewOutcome::NotFound);
        }
        if let Some(expected_basis) = basis
            && *recovered.checkpoint().basis() != *expected_basis
        {
            return Ok(NativeScreenshotViewOutcome::StaleBasis);
        }
        let binding = recovered
            .checkpoint()
            .binding(seat_id)
            .map_err(|e| NativeSourceError(Failure::Checkpoint(e)))?;
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|e| NativeSourceError(Failure::Initial(e)))?;
        let (snapshot, knowledge) = if let Some(view) = repository.read_existing_live_view(
            &self.store,
            binding.clone(),
            &recovered,
            &display,
        )? {
            let knowledge = recovered.checkpoint().seat_knowledge(
                seat_id,
                &display,
                Some(view.scope()),
                view.snapshot(),
            );
            (view.into_snapshot(), knowledge)
        } else {
            let mut scope = NativeScope::new(recovered.checkpoint().state(), binding)
                .map_err(|e| NativeSourceError(Failure::Bridge(e)))?;
            let metadata = NativeProjectionMetadata {
                through_event_sequence: recovered.source().last_event_sequence().clone(),
                deadline_at: None,
                disclosure: NativeDisclosure::LiveParticipant,
            };
            let snapshot = scope.project(&metadata, &display).map_err(|_| invalid())?;
            let knowledge =
                recovered
                    .checkpoint()
                    .seat_knowledge(seat_id, &display, Some(&scope), &snapshot);
            (snapshot, knowledge)
        };
        Ok(NativeScreenshotViewOutcome::View {
            snapshot: Box::new(snapshot),
            knowledge: Box::new(knowledge),
        })
    }
}

#[cfg(test)]
mod step_tests {
    use super::*;

    #[test]
    fn observed_view_skips_second_recovery_but_the_next_view_reads_again() {
        // Count source reads independently of Storage and SQL latency. The
        // revision stands for a cut, not a qualified engine checkpoint.
        let seat = Uuid::from_u128(1);
        let mut reads = 0;
        let mut read = || {
            reads += 1;
            Ok(Some(reads))
        };
        let mut observed = Some(ActingViewSource {
            seat,
            cut: Box::new(read().unwrap().unwrap()),
        });
        for expected in [1, 2] {
            let outcome = with_controller_source(seat, observed.take(), &mut read, |revision| {
                assert_eq!(*revision, expected);
                Ok(NativeControllerViewOutcome::Stale)
            })
            .unwrap();
            assert!(matches!(outcome, NativeControllerViewOutcome::Stale));
        }
        assert_eq!(reads, 2);
    }

    #[test]
    fn a_rebound_controller_cannot_issue_a_different_seats_observation() {
        let observed = ActingViewSource {
            seat: Uuid::from_u128(1),
            cut: Box::new(1),
        };
        let result = with_controller_source(
            Uuid::from_u128(2),
            Some(observed),
            || panic!("must restart the step"),
            |_| panic!("must not issue"),
        )
        .unwrap();
        assert!(matches!(result, NativeControllerViewOutcome::Stale));
    }
}
