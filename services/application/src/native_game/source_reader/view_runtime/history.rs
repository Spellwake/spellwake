//! Own-seat history pages. Published games use the original verified archive,
//! while unpublished games use a native walk. Neither path reveals other seats.
use super::super::{cuts::HistoryCut, history_page::PageScope, replay_archive::ReplayTarget};
use super::*;
use crate::player_wire::{PlayerHistoryPage, PlayerHistoryQuery};

/// History-specific delivery result inside the common refusal envelope.
pub(crate) enum NativeHistoryRead {
    /// Verified page; the caller still renews the actor before publication.
    Page(Box<PlayerHistoryPage>),
    /// The supplied cursor is unknown, foreign, snapshot-purpose or another
    /// disclosure. There is deliberately no reset-to-start fallback.
    CursorUnavailable,
}
impl NativeGameRuntime {
    /// Compose one own-seat history page from the accepted historical source.
    /// Client fields select game/context/cursor/limit only, never viewer or
    /// disclosure. Complete access is renewed after composition, including on
    /// composition errors; the HTTP caller renews the bearer afterwards.
    ///
    /// # Errors
    /// Rejects invalid scope, unavailable/malformed sources, recovery or page
    /// budget exhaustion and every strict scan/cursor/delta validation failure.
    pub(crate) fn history_page(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        query: &PlayerHistoryQuery,
    ) -> Result<NativeReadOutcome<NativeHistoryRead>, NativeSourceError> {
        let request = PlayerViewRequest {
            game_id: query.game_id,
            context_id: query.context_id,
        };
        request.validate().map_err(|_| invalid())?;
        let access = match repository.human_access(actor, request.game_id, request.context_id)? {
            NativeHumanAccessOutcome::Granted(access) => access,
            NativeHumanAccessOutcome::Unauthorized => {
                return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unauthorized));
            }
            NativeHumanAccessOutcome::Unavailable => {
                return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unavailable));
            }
        };
        // The replay timeline must remain readable after a binary or catalogue
        // upgrade. Never reconstruct a published game's history with new rules.
        if let Some(manifest) = access.replay().0
            && (access.completed_disclosure().is_some() || access.operational_no_contest())
        {
            let composed = (|| {
                let mut budget = self.recovery.clone();
                let archive = repository
                    .read_portable_selection(
                        &self.store,
                        ReplayTarget {
                            game: request.game_id,
                            context: request.context_id,
                            manifest,
                        },
                        access.viewer_seat_id(),
                        NativeDisclosure::LiveParticipant,
                        None,
                        Some(query),
                        &mut budget,
                    )?
                    .ok_or_else(invalid)?;
                let source = archive.cut_source();
                let tip = source.cuts.last().ok_or_else(invalid)?.snapshot();
                if archive.manifest_id() != manifest
                    || archive.release_id() != replay::current_release(repository, &request)?
                    || tip.basis != access.basis()
                    || &tip.through_event_sequence != access.frontier()
                    || tip.viewer_seat_id != access.viewer_seat_id()
                    || source.disclosure != NativeDisclosure::LiveParticipant
                {
                    return Err(invalid());
                }
                let at_index = source.cuts.len() - 1;
                let previous = match &query.cursor {
                    None => None,
                    Some(cursor) => match repository.read_cut_history_cursor(
                        &source,
                        at_index,
                        cursor,
                        Some(&mut budget),
                    )? {
                        Some(previous) => Some(previous),
                        None => return Ok(NativeHistoryRead::CursorUnavailable),
                    },
                };
                let (page, _) = repository.compose_cut_page(
                    &source,
                    PageScope {
                        at_index,
                        access: Some(&access),
                        reserved: 0,
                    },
                    query,
                    previous.as_ref(),
                    &mut budget,
                )?;
                Ok(NativeHistoryRead::Page(Box::new(page)))
            })();
            #[cfg(test)]
            self.observe_read_delivery(TestDeliveryStage::ArchiveHistoryCompose, repository, None);
            if let Some(outcome) = Self::refresh(repository, actor, &request, &access, None)? {
                return Ok(NativeReadOutcome::Refused(outcome));
            }
            return composed.map(NativeReadOutcome::Ready);
        }
        let cache_key = access.history_cache_key(self.programs.identity().hex());
        let history = match self
            .histories
            .get(&cache_key)
            .filter(|cached| access.matches_source(cached.recovered()))
        {
            Some(cached) => cached,
            None => {
                let computed = match repository.project_human_history_cached(
                    &self.store,
                    &self.programs,
                    &access,
                    self.recovery.clone(),
                    Some((&self.views, self.programs.identity().hex())),
                ) {
                    Ok(Some(history)) => std::sync::Arc::new(history),
                    Ok(None) => {
                        return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unavailable));
                    }
                    Err(error) => {
                        #[cfg(test)]
                        self.observe_read_delivery(
                            TestDeliveryStage::HistoryCompose,
                            repository,
                            None,
                        );
                        if let Some(outcome) =
                            Self::refresh(repository, actor, &request, &access, None)?
                        {
                            return Ok(NativeReadOutcome::Refused(outcome));
                        }
                        return Err(error);
                    }
                };
                self.histories
                    .record(cache_key, std::sync::Arc::clone(&computed));
                computed
            }
        };
        let composed = (|| {
            let mut budget = history.remaining_budget();
            let previous = match &query.cursor {
                None => None,
                Some(requested) => {
                    let source = history.cut_source();
                    let tip = source.cuts.len().checked_sub(1).ok_or_else(invalid)?;
                    match repository.read_cut_history_cursor(
                        &source,
                        tip,
                        requested,
                        Some(&mut budget),
                    )? {
                        Some(previous) => Some(previous),
                        None => return Ok(NativeHistoryRead::CursorUnavailable),
                    }
                }
            };
            repository
                .compose_human_history_page(
                    &access,
                    &history,
                    query,
                    previous.as_ref(),
                    &mut budget,
                )
                .map(|page| NativeHistoryRead::Page(Box::new(page)))
        })();
        #[cfg(test)]
        self.observe_read_delivery(
            TestDeliveryStage::HistoryCompose,
            repository,
            Some(history.recovered()),
        );
        if let Some(outcome) = Self::refresh(
            repository,
            actor,
            &request,
            &access,
            Some(history.recovered()),
        )? {
            return Ok(NativeReadOutcome::Refused(outcome));
        }
        composed.map(NativeReadOutcome::Ready)
    }
}
