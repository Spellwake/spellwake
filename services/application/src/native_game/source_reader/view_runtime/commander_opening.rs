//! Open and deliver previously admitted reservations through a release-bound native worker.
use super::*;
use crate::{
    account::FormatSummary,
    backend::{BackendClient, BackendConfig},
    native_game::{
        AdmissionManifest, CommanderRelease,
        preparation_source::{NativePreparationRepository, NativeReservedGameSource},
    },
    player_wire::PlayerBasis,
};
use sha2::{Digest, Sha256};
use std::time::Duration;

use super::qualified_opening::{OpenGameOutcome, OpeningMaterial, open_qualified};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpeningPage {
    items: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ClockJob {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::object")]
    basis: PlayerBasis,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClockPage {
    #[serde(deserialize_with = "crate::provider_json::objects")]
    items: Vec<ClockJob>,
}

// Produce the original unfiltered entropy tape. Count words accepted by
// every permitted library bound so deterministic rejection does not exhaust it.
fn opening_entropy(
    game: Uuid,
    context: Uuid,
    seeds: [Uuid; 2],
    meta: &crate::native_game::preparation_source::NativeReservedGameMetadata,
) -> Result<Vec<NativeRevision>, NativeSourceError> {
    let prefix = Sha256::new()
        .chain_update(b"spellwake-commander-opening-entropy-v1")
        .chain_update(game.as_bytes())
        .chain_update(context.as_bytes())
        .chain_update(seeds[0].as_bytes())
        .chain_update(seeds[1].as_bytes());
    let seats = meta.seats.len();
    let bound = meta.entropy_bound(99);
    let minimum = meta.variant_entropy_words()
        + 98 * seats * (1 + spellwake_engine::opening::HAND_SIZE + usize::from(seats > 2));
    let mut entropy = Vec::with_capacity(minimum);
    let mut accepted = 0;
    for counter in 0..16_384_u32 {
        let block = prefix
            .clone()
            .chain_update(counter.to_be_bytes())
            .finalize();
        for word in block.as_slice().as_chunks::<8>().0 {
            let value = u64::from_be_bytes(*word);
            entropy.push(NativeRevision::from(value));
            accepted += usize::from(value <= u64::MAX - bound);
            if accepted >= minimum {
                return Ok(entropy);
            }
        }
    }
    Err(invalid())
}

/// Open one already admitted Commander reservation using the configured private
/// backend. The Game ID is an identifier, not a grant of release authority.
/// Returns false for a missing reservation or a starter choice still pending.
///
/// # Errors
/// Rejects unrecognized formats, invalid reservations/releases, missing runtime
/// inputs, and failures to retain or accept the exact opening.
pub fn open_commander_game_from_env(game: Uuid) -> Result<bool, Box<dyn Error>> {
    CommanderWorker::from_env()?.open(game)
}

/// Open an already admitted Commander reservation using the caller's live
/// `NativeGameRuntime` and `CommanderRelease` without reloading the catalog.
///
/// Checks opening readiness before fetching the full 4-player admission payload
/// so pending starter decisions avoid redundant 400-card reads and revalidation.
pub(super) fn open_commander_with_material(
    runtime: &NativeGameRuntime,
    owner: &NativeHostOwner,
    manifest: &CommanderRelease,
    repository: &NativeSourceRepository,
    reservation: &NativeReservedGameSource,
    material: OpeningMaterial,
    format: &FormatSummary,
) -> Result<Option<Uuid>, Box<dyn Error>> {
    let meta = reservation.metadata();
    let game = meta.game_id;
    if !material.ready {
        return Ok(None);
    }
    if format.id != meta.format_id || format.key != "commander" {
        return Err(invalid().into());
    }
    let allow_custom =
        meta.allow_custom_cards && meta.mode == crate::decks::PlayMode::Open && !meta.competitive;
    let mode_profile_ok = if meta.competitive {
        meta.mode == crate::decks::PlayMode::Collection
            && CommanderRelease::is_ranked_cedh_profile(&meta.profile)
    } else {
        (meta.mode == crate::decks::PlayMode::Open
            || (meta.mode == crate::decks::PlayMode::Collection && !meta.allow_custom_cards))
            && manifest.accepts_casual_profile(&meta.profile)
    };
    if !mode_profile_ok
        || !manifest.binds(
            &runtime.programs,
            &meta.release,
            meta.format_id,
            &meta.profile,
            meta.legality_revision_id,
        )
        || !meta.seats.iter().all(|seat| {
            manifest.validate_deck_with_custom(
                &runtime.programs,
                &seat.entries,
                &seat.custom_entries,
                allow_custom,
            )
        })
    {
        return Err(invalid().into());
    }
    let context = material
        .context_id
        .filter(|id| !id.is_nil())
        .ok_or_else(invalid)?;
    let first = material.first_seat_id.ok_or_else(invalid)?;
    let seeds = [
        material.seed_a.ok_or_else(invalid)?,
        material.seed_b.ok_or_else(invalid)?,
    ];
    let entropy = opening_entropy(game, context, seeds, meta)?;
    let root = prepare_reserved_commander_opening(
        context,
        &runtime.programs,
        reservation,
        format,
        first,
        entropy,
    )?;
    runtime.accept_prepared_opening(
        repository,
        reservation,
        owner,
        context,
        root.with_entropy_reserve(seeds)?,
        "native-commander-opening-v1",
    )?;
    Ok(Some(context))
}

pub(crate) fn open_commander_game_with_runtime(
    backend: BackendClient,
    runtime: &NativeGameRuntime,
    manifest: &CommanderRelease,
    game: Uuid,
) -> Result<OpenGameOutcome, Box<dyn Error>> {
    let preparation = NativePreparationRepository::new(backend.clone());
    let repository = NativeSourceRepository::new(backend);
    let owner = NativeHostOwner::new(&std::env::var("SPELLWAKE_NATIVE_HOST_OWNER")?)?;
    let material: OpeningMaterial = repository.native_record(
        "read_native_opening_material",
        &json!({"p_game":game}),
        None,
    )?;
    if !material.ready {
        if let Ok(Some(active)) = repository.read(game) {
            return Ok(OpenGameOutcome::AlreadyActive {
                context_id: active.context_ids().0,
            });
        }
        return Ok(OpenGameOutcome::PendingStarter);
    }
    let Some(reservation) = preparation.reserved_game(game)? else {
        if let Ok(Some(active)) = repository.read(game) {
            return Ok(OpenGameOutcome::AlreadyActive {
                context_id: active.context_ids().0,
            });
        }
        return Ok(OpenGameOutcome::PendingStarter);
    };
    let format = preparation.constructed_format_summary(reservation.metadata().format_id)?;
    let Some(context_id) = open_commander_with_material(
        runtime,
        &owner,
        manifest,
        &repository,
        &reservation,
        material,
        &format,
    )?
    else {
        return Ok(OpenGameOutcome::PendingStarter);
    };
    Ok(OpenGameOutcome::Opened { context_id })
}

enum WorkerRelease {
    Commander(CommanderRelease),
    Qualified(AdmissionManifest),
}

/// Sweep all due opening / turn response-timeout clocks for one release using the
/// shared live `NativeGameRuntime`, updating `CheckpointCache` and waking SSE
/// streams immediately so expired mulligan/response windows never deadlock a table.
pub(crate) fn sweep_due_response_clocks_with_runtime(
    backend: BackendClient,
    runtime: &NativeGameRuntime,
    release_id: Uuid,
    clock_rpc: &str,
    owner: &NativeHostOwner,
) -> usize {
    let repository = NativeSourceRepository::new(backend);
    let mut after: Option<Uuid> = None;
    let mut expired = 0usize;
    loop {
        let page: ClockPage = match repository.native_record(
            clock_rpc,
            &json!({
                "p_release": release_id,
                "p_owner": owner.as_str(),
                "p_after": after,
                "p_limit": 32
            }),
            None,
        ) {
            Ok(page) => page,
            Err(err) => {
                tracing::debug!(rpc = clock_rpc, error = ?err, "due response clock sweep skipped");
                break;
            }
        };
        if page.items.is_empty() {
            break;
        }
        let count = page.items.len();
        let last_id = page.items.last().map(|job| job.id);
        for job in &page.items {
            if job.id != job.basis.game_id {
                continue;
            }
            if let Err(err) = runtime.flush_live_game(&repository, job.id) {
                tracing::warn!(
                    game_id = %job.id,
                    error = %err,
                    "skipping native response clock expiry because RAM flush failed"
                );
                continue;
            }
            match expire_response_clock_job(&repository, runtime, release_id, owner, job) {
                Ok(true) => {
                    expired += 1;
                    tracing::info!(game_id = %job.id, "expired due native response deadline");
                }
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(game_id = %job.id, error = ?err, "native response clock expiry failed");
                }
            }
        }
        if count < 32 {
            break;
        }
        after = last_id;
    }
    expired
}

fn expire_response_clock_job(
    repository: &NativeSourceRepository,
    runtime: &NativeGameRuntime,
    release_id: Uuid,
    owner: &NativeHostOwner,
    job: &ClockJob,
) -> Result<bool, Box<dyn Error>> {
    let Some(source) = repository.recover_owned_history_cached(
        job.id,
        &runtime.store,
        &runtime.programs,
        runtime.recovery.clone(),
        owner,
        &runtime.checkpoints,
    )?
    else {
        return Ok(false);
    };
    if source.source().context_ids().1 != release_id {
        return Ok(false);
    }
    let checkpoint = source.checkpoint();
    if checkpoint.basis() != &job.basis {
        return Ok(false);
    }
    let Some(seat) = checkpoint.opening_response_seat()? else {
        return Ok(false);
    };
    let Some(wait) = repository.opening_response_wait(job.id)? else {
        return Ok(false);
    };
    if !wait.due_at(checkpoint) {
        return Ok(false);
    }
    let proposal = wait.prepare(checkpoint)?;
    let store = &runtime.store;
    let input = store.retain(
        job.id,
        job.basis.context_id,
        NativeArtifactRole::Input,
        proposal.record(),
    )?;
    let next = checkpoint.append(store, input, NativeCheckpointInput::ResponseTimeout, seat)?;
    if next.candidate() != proposal.candidate() {
        return Err(invalid().into());
    }
    next.retain(store)?;
    next.prepare_event()?.retain(store)?;
    next.prepare_results()?.retain(store)?;
    let original = NativeSystemOriginal::prepare_response_timeout(job.request_id, &source, &next)?;
    repository.commit_opening_response_timeout(store, &source, job.request_id, &next, &original)?;
    let next_seq = source
        .source()
        .last_event_sequence()
        .checked_add(&crate::amount::Amount::from(1))
        .ok()
        .map(|seq| (source.history_evidence(), seq));
    runtime.checkpoints.record(
        job.id,
        checkpoint.initial_reference().as_str(),
        runtime.programs.identity().hex(),
        next.clone(),
        next_seq,
    );
    runtime.notify_game(job.id, next.basis().revision.get());
    Ok(true)
}

impl WorkerRelease {
    fn id(&self) -> Uuid {
        match self {
            Self::Commander(manifest) => manifest.release_id,
            Self::Qualified(manifest) => manifest.release_id(),
        }
    }

    fn sources(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Commander(_) => (
                "read_commander_opening_page",
                "read_commander_clock_page",
                "read_commander_handoff_page",
            ),
            Self::Qualified(_) => (
                "read_private_pilot_opening_page",
                "read_private_pilot_clock_page",
                "read_private_pilot_handoff_page",
            ),
        }
    }
}

/// Release-bound native opening, clock and handoff delivery.
pub struct ReleaseOpeningWorker {
    backend: BackendClient,
    preparation: NativePreparationRepository,
    repository: NativeSourceRepository,
    runtime: NativeGameRuntime,
    owner: NativeHostOwner,
    release: WorkerRelease,
}

pub use ReleaseOpeningWorker as CommanderWorker;

impl ReleaseOpeningWorker {
    /// Load the private application connections and the approved release manifest.
    ///
    /// # Errors
    /// Rejects missing or inconsistent deployment settings and retained source inputs.
    pub fn from_env() -> Result<Self, Box<dyn Error>> {
        Self::with_release(WorkerRelease::Commander(
            CommanderRelease::from_env()?.ok_or_else(invalid)?,
        ))
    }

    /// Load the accepted Constructed and Limited pilot manifest and its private backend.
    ///
    /// # Errors
    /// Rejects invalid configuration, backend connections and unverified release inputs.
    pub fn qualified_from_env() -> Result<Self, Box<dyn Error>> {
        Self::with_release(WorkerRelease::Qualified(
            AdmissionManifest::from_env()?.ok_or_else(invalid)?,
        ))
    }

    fn with_release(mut release: WorkerRelease) -> Result<Self, Box<dyn Error>> {
        let base = std::env::var("SPELLWAKE_SUPABASE_URL")?;
        let secret = std::env::var("SPELLWAKE_SUPABASE_SECRET_KEY")?;
        let commander = match &mut release {
            WorkerRelease::Commander(release) => Some(release),
            WorkerRelease::Qualified(_) => None,
        };
        let runtime = NativeGameRuntime::from_env_with_release(
            &base,
            &secret,
            commander,
            None,
            &crate::native_game::ReleaseStartup::default(),
        )?
        .ok_or_else(invalid)?;
        Ok(Self {
            backend: BackendClient::new(
                BackendConfig::new(&base, &secret)?,
                "native-release-opening",
                Duration::from_secs(60),
            )?,
            preparation: NativePreparationRepository::from_env()?,
            repository: NativeSourceRepository::from_env()?,
            runtime,
            owner: NativeHostOwner::new(&std::env::var("SPELLWAKE_NATIVE_HOST_OWNER")?)?,
            release,
        })
    }

    /// Process ready openings, due opening clocks and handoffs for this release.
    ///
    /// # Errors
    /// Propagates malformed delivery pages or any independent delivery failure.
    pub fn sweep(&self) -> Result<usize, Box<dyn Error>> {
        let (openings, clocks, handoffs) = self.release.sources();
        let mut opened = 0;
        let opening = self.deliver_pages(openings, |game| {
            opened += usize::from(self.open(game)?);
            Ok(())
        });
        let clocks = self.deliver_clocks(clocks);
        let handoffs = self.deliver_pages(handoffs, |handoff| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Delivery {
                status: String,
            }
            let delivery: Delivery = self.repository.native_record(
                "deliver_native_match_handoff",
                &json!({"p_handoff":handoff}),
                None,
            )?;
            if !matches!(delivery.status.as_str(), "accepted" | "waiting") {
                return Err(invalid().into());
            }
            Ok(())
        });
        opening?;
        clocks?;
        handoffs?;
        Ok(opened)
    }

    fn deliver_clocks(&self, name: &str) -> Result<(), Box<dyn Error>> {
        let mut after = None;
        let mut failed = false;
        loop {
            let ClockPage { items } = self.repository.native_record(
                name,
                &json!({"p_release":self.release.id(),"p_owner":self.owner.as_str(),
                    "p_after":after,"p_limit":32}),
                None,
            )?;
            if items.len() > 32
                || items.windows(2).any(|pair| pair[0].id >= pair[1].id)
                || items
                    .first()
                    .is_some_and(|job| after.is_some_and(|last| job.id <= last))
                || items.iter().any(|job| job.id != job.basis.game_id)
            {
                return Err(invalid().into());
            }
            for job in &items {
                if let Err(error) = self.expire_opening_response(job) {
                    eprintln!("native opening clock {} failed: {error}", job.id);
                    failed = true;
                }
            }
            if items.len() < 32 {
                break;
            }
            after = items.last().map(|job| job.id);
        }
        if failed {
            return Err("one or more native opening clock deliveries failed".into());
        }
        Ok(())
    }

    fn expire_opening_response(&self, job: &ClockJob) -> Result<(), Box<dyn Error>> {
        let Some(source) = self.repository.recover_owned_history(
            job.id,
            &self.runtime.store,
            &self.runtime.programs,
            self.runtime.recovery.clone(),
            &self.owner,
        )?
        else {
            return Ok(());
        };
        if source.source().context_ids().1 != self.release.id() {
            return Err(invalid().into());
        }
        let checkpoint = source.checkpoint();
        if checkpoint.basis() != &job.basis {
            return Ok(());
        }
        let Some(seat) = checkpoint.opening_response_seat()? else {
            return Ok(());
        };
        let Some(wait) = self.repository.opening_response_wait(job.id)? else {
            return Ok(());
        };
        if !wait.due_at(checkpoint) {
            return Ok(());
        }
        let proposal = wait.prepare(checkpoint)?;
        let store = &self.runtime.store;
        let input = store.retain(
            job.id,
            job.basis.context_id,
            NativeArtifactRole::Input,
            proposal.record(),
        )?;
        let next = checkpoint.append(store, input, NativeCheckpointInput::ResponseTimeout, seat)?;
        if next.candidate() != proposal.candidate() {
            return Err(invalid().into());
        }
        next.retain(store)?;
        next.prepare_event()?.retain(store)?;
        next.prepare_results()?.retain(store)?;
        let original =
            NativeSystemOriginal::prepare_response_timeout(job.request_id, &source, &next)?;
        self.repository.commit_opening_response_timeout(
            store,
            &source,
            job.request_id,
            &next,
            &original,
        )?;
        Ok(())
    }

    fn deliver_pages(
        &self,
        name: &str,
        mut deliver: impl FnMut(Uuid) -> Result<(), Box<dyn Error>>,
    ) -> Result<(), Box<dyn Error>> {
        let mut after = None;
        let mut failed = false;
        loop {
            let OpeningPage { items: page } = self.repository.native_record(
                name,
                &json!({"p_release":self.release.id(),"p_after":after,"p_limit":32}),
                None,
            )?;
            if page.len() > 32
                || page.windows(2).any(|pair| pair[0] >= pair[1])
                || page
                    .first()
                    .is_some_and(|id| id.is_nil() || after.is_some_and(|last| *id <= last))
            {
                return Err(invalid().into());
            }
            let count = page.len();
            after = page.last().copied();
            for id in page {
                if let Err(error) = deliver(id) {
                    eprintln!("native release delivery failed for {id}: {error}");
                    failed = true;
                }
            }
            if count < 32 {
                break;
            }
        }
        if failed {
            return Err("one or more native release deliveries failed".into());
        }
        Ok(())
    }

    /// Open an already admitted game for this worker's release.
    ///
    /// # Errors
    /// Rejects mismatched retained content and any failure to record the opening.
    pub fn open(&self, game: Uuid) -> Result<bool, Box<dyn Error>> {
        let material: OpeningMaterial = self.repository.native_record(
            "read_native_opening_material",
            &json!({"p_game":game}),
            None,
        )?;
        if !material.ready {
            return Ok(false);
        }
        let Some(reservation) = self.preparation.reserved_game(game)? else {
            return Ok(false);
        };
        let manifest = match &self.release {
            WorkerRelease::Commander(manifest) => manifest,
            WorkerRelease::Qualified(manifest) => {
                return open_qualified(
                    &self.runtime,
                    &self.owner,
                    manifest,
                    &self.preparation,
                    &self.repository,
                    &reservation,
                );
            }
        };
        let meta = reservation.metadata();
        let bytes = self.backend.select_bytes_bounded(
            "format",
            &[
                ("select", "id,key,name".to_owned()),
                ("id", format!("eq.{}", meta.format_id)),
            ],
            4096,
        )?;
        let [format]: [FormatSummary; 1] = serde_json::from_slice(&bytes)?;
        if format.id != meta.format_id || format.key != "commander" {
            return Err(invalid().into());
        }
        let runtime = &self.runtime;
        let allow_custom = meta.allow_custom_cards
            && meta.mode == crate::decks::PlayMode::Open
            && !meta.competitive;
        let mode_profile_ok = if meta.competitive {
            meta.mode == crate::decks::PlayMode::Collection
                && CommanderRelease::is_ranked_cedh_profile(&meta.profile)
        } else {
            (meta.mode == crate::decks::PlayMode::Open
                || (meta.mode == crate::decks::PlayMode::Collection && !meta.allow_custom_cards))
                && manifest.accepts_casual_profile(&meta.profile)
        };
        if !mode_profile_ok
            || !manifest.binds(
                &runtime.programs,
                &meta.release,
                meta.format_id,
                &meta.profile,
                meta.legality_revision_id,
            )
            || !meta.seats.iter().all(|seat| {
                manifest.validate_deck_with_custom(
                    &runtime.programs,
                    &seat.entries,
                    &seat.custom_entries,
                    allow_custom,
                )
            })
        {
            return Err(invalid().into());
        }
        let context = material
            .context_id
            .filter(|id| !id.is_nil())
            .ok_or_else(invalid)?;
        let first = material.first_seat_id.ok_or_else(invalid)?;
        let seeds = [
            material.seed_a.ok_or_else(invalid)?,
            material.seed_b.ok_or_else(invalid)?,
        ];
        let entropy = opening_entropy(game, context, seeds, meta)?;
        let root = prepare_reserved_commander_opening(
            context,
            &runtime.programs,
            &reservation,
            &format,
            first,
            entropy,
        )?;
        runtime.accept_prepared_opening(
            &self.repository,
            &reservation,
            &self.owner,
            context,
            root.with_entropy_reserve(seeds)?,
            "native-commander-opening-v1",
        )?;
        Ok(true)
    }
}
