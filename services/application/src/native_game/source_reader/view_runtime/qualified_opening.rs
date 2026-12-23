//! Persist an opening through the original native receipts for both admission families.
use super::*;
use crate::{
    admission_ports::{AcceptReservedGame, OpeningArtifacts},
    native_game::preparation_source::{NativePreparationRepository, NativeReservedGameSource},
};
use sha2::{Digest, Sha256};
use std::error::Error;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct OpeningMaterial {
    pub(super) ready: bool,
    pub(super) context_id: Option<Uuid>,
    pub(super) first_seat_id: Option<Uuid>,
    pub(super) seed_a: Option<Uuid>,
    pub(super) seed_b: Option<Uuid>,
}

impl NativeGameRuntime {
    pub(super) fn accept_prepared_opening(
        &self,
        repository: &NativeSourceRepository,
        reservation: &NativeReservedGameSource,
        owner: &NativeHostOwner,
        context: Uuid,
        root: PreparedNativeOpening,
        context_revision: &str,
    ) -> Result<(), Box<dyn Error>> {
        let meta = reservation.metadata();
        let game = meta.game_id;
        let expected_initial = root.reference().clone();
        let initial_bytes = root.original_bytes().to_vec();
        let checkpoint = NativeCheckpoint::initial(root)?;
        let results_proof = checkpoint.prepare_results()?;
        let event_proof = checkpoint.prepare_event()?;
        let store = &self.store;
        // Upload all four content-addressed opening artifacts concurrently using fast
        // create-only POSTs (falling back to full SHA-256 readback only on non-2xx/409).
        let (initial, state, facts, event) =
            std::thread::scope(|scope| -> Result<_, Box<dyn Error>> {
                let initial_h = scope.spawn(|| {
                    store.retain_new_fast(
                        game,
                        context,
                        NativeArtifactRole::Initial,
                        &initial_bytes,
                    )
                });
                let state_h = scope.spawn(|| checkpoint.retain_new_fast(store));
                let facts_h = scope.spawn(|| results_proof.retain_new_fast(store));
                let event = event_proof.retain_new_fast(store)?;
                let initial = initial_h.join().map_err(|_| invalid())??;
                let state = state_h.join().map_err(|_| invalid())??;
                let facts = facts_h.join().map_err(|_| invalid())??;
                Ok((initial, state, facts, event))
            })?;
        if initial != expected_initial {
            return Err(invalid().into());
        }
        let opening = OpeningArtifacts::from_bytes(&serde_json::to_vec(&json!({
            "contextId":context,"snapshotRef":initial,"contextRevision":context_revision,
            "qualificationRef":meta.admission_qualification_ref.as_str(),"stateRef":state,
            "eventRef":event,"factsRef":facts,"eventSchemaRevision":"native-transition-v1",
            "clockObservation":checkpoint.opening_clock_observation()?
        }))?)?;
        let command = AcceptReservedGame {
            game_id: game,
            match_id: meta.match_id,
            expected_revision: meta.match_revision.clone(),
            original_accepted_basis: Some(meta.match_revision.clone()),
            owner: owner.as_str().parse()?,
            opening,
        };
        let original =
            NativeSystemOriginal::prepare_opening(&command, &checkpoint, &self.programs)?;
        repository.accept_opening(
            &self.store,
            reservation,
            &command,
            &checkpoint,
            &self.programs,
            &original,
        )?;
        // Warm the in-memory checkpoint cache immediately so the first `/view`,
        // `/stream`, and AI driver ticks avoid a cold Storage round-trip.
        self.checkpoints.record(
            game,
            initial.as_str(),
            self.programs.identity().hex(),
            checkpoint,
            None,
        );
        self.notify_game(game, 0);
        Ok(())
    }
}

/// Result of attempting to open a reserved native game in-process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenGameOutcome {
    /// Starter decision is still pending or reservation is not yet ready.
    PendingStarter,
    /// Another worker or request already transitioned the game to active.
    AlreadyActive { context_id: Uuid },
    /// This call opened the reserved game and warmed its initial checkpoint.
    Opened { context_id: Uuid },
}

/// Open an already admitted reserved game (Commander or Constructed/Limited) in a
/// single pass: fetches opening material and reservation once, resolves the cached
/// format summary once, and routes directly to the matching admission family.
pub(crate) fn open_reserved_game_with_runtime(
    backend: BackendClient,
    runtime: &NativeGameRuntime,
    commander: Option<&CommanderRelease>,
    admission: Option<&AdmissionManifest>,
    owner: Option<&NativeHostOwner>,
    game: Uuid,
) -> Result<OpenGameOutcome, Box<dyn Error>> {
    let preparation = NativePreparationRepository::new(backend.clone());
    let repository = NativeSourceRepository::new(backend);
    let material: OpeningMaterial = repository.native_record(
        "read_native_opening_material",
        &json!({"p_game": game}),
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
    let context_opt = if format.key == "commander" {
        let Some(manifest) = commander else {
            return Ok(OpenGameOutcome::PendingStarter);
        };
        let env_owner;
        let resolved_owner = match owner {
            Some(o) => o,
            None => {
                env_owner = NativeHostOwner::new(&std::env::var("SPELLWAKE_NATIVE_HOST_OWNER")?)?;
                &env_owner
            }
        };
        super::commander_opening::open_commander_with_material(
            runtime,
            resolved_owner,
            manifest,
            &repository,
            &reservation,
            material,
            &format,
        )?
    } else {
        let (Some(manifest), Some(owner)) = (admission, owner) else {
            return Ok(OpenGameOutcome::PendingStarter);
        };
        open_qualified_with_material(
            runtime,
            owner,
            manifest,
            &preparation,
            &repository,
            &reservation,
            material,
        )?
    };
    match context_opt {
        Some(context_id) => Ok(OpenGameOutcome::Opened { context_id }),
        None => Ok(OpenGameOutcome::PendingStarter),
    }
}

/// Open an already admitted Constructed or Limited reservation using the caller's
/// live `NativeGameRuntime` and `AdmissionManifest` without reloading the catalog.
pub(crate) fn open_qualified_game_with_runtime(
    backend: BackendClient,
    runtime: &NativeGameRuntime,
    manifest: &AdmissionManifest,
    owner: &NativeHostOwner,
    game: Uuid,
) -> Result<OpenGameOutcome, Box<dyn Error>> {
    let preparation = NativePreparationRepository::new(backend.clone());
    let repository = NativeSourceRepository::new(backend);
    let material: OpeningMaterial = repository.native_record(
        "read_native_opening_material",
        &json!({"p_game": game}),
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
    let Some(context_id) = open_qualified_with_material(
        runtime,
        owner,
        manifest,
        &preparation,
        &repository,
        &reservation,
        material,
    )?
    else {
        return Ok(OpenGameOutcome::PendingStarter);
    };
    Ok(OpenGameOutcome::Opened { context_id })
}

/// Open an already admitted Custom Card Playtest reservation directly into a mid-game
/// Turn 5 Precombat Main Phase state with the custom card in the human player's hand.
pub(crate) fn open_custom_playtest_game_with_runtime(
    backend: BackendClient,
    runtime: &NativeGameRuntime,
    manifest: &AdmissionManifest,
    owner: &NativeHostOwner,
    game: Uuid,
    set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
) -> Result<OpenGameOutcome, Box<dyn Error>> {
    let preparation = NativePreparationRepository::new(backend.clone());
    let repository = NativeSourceRepository::new(backend);
    let material: OpeningMaterial = repository.native_record(
        "read_native_opening_material",
        &json!({"p_game": game}),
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
    let meta = reservation.metadata();
    let Some(_format) = manifest.reserved_format(&preparation, meta)? else {
        return Ok(OpenGameOutcome::PendingStarter);
    };
    let context = material
        .context_id
        .filter(|id| !id.is_nil())
        .ok_or_else(invalid)?;
    let first = material.first_seat_id.ok_or_else(invalid)?;
    let seeds = [
        material.seed_a.ok_or_else(invalid)?,
        material.seed_b.ok_or_else(invalid)?,
    ];
    let entropy = opening_entropy(game, context, seeds, 1024, 60)?;
    let root = crate::native_game::initial_source::prepare_custom_playtest_opening(
        context,
        &runtime.programs,
        &reservation,
        first,
        entropy,
        set_plugin,
    )?;
    runtime.accept_prepared_opening(
        &repository,
        &reservation,
        owner,
        context,
        root.with_entropy_reserve(seeds)?,
        "native-custom-playtest-opening-v1",
    )?;
    Ok(OpenGameOutcome::Opened {
        context_id: context,
    })
}

/// Open an exact previously admitted Constructed or Limited game.
///
/// # Errors
/// Rejects invalid worker settings, mismatched release inputs, malformed
/// opening material, and failures to record the canonical opening receipt.
pub fn open_qualified_game_from_env(game: Uuid) -> Result<bool, Box<dyn Error>> {
    super::ReleaseOpeningWorker::qualified_from_env()?.open(game)
}

pub(super) fn open_qualified(
    runtime: &NativeGameRuntime,
    owner: &NativeHostOwner,
    manifest: &AdmissionManifest,
    preparation: &NativePreparationRepository,
    repository: &NativeSourceRepository,
    reservation: &NativeReservedGameSource,
) -> Result<bool, Box<dyn Error>> {
    let game = reservation.metadata().game_id;
    let material: OpeningMaterial = repository.native_record(
        "read_native_opening_material",
        &json!({"p_game":game}),
        None,
    )?;
    Ok(open_qualified_with_material(
        runtime,
        owner,
        manifest,
        preparation,
        repository,
        reservation,
        material,
    )?
    .is_some())
}

fn open_qualified_with_material(
    runtime: &NativeGameRuntime,
    owner: &NativeHostOwner,
    manifest: &AdmissionManifest,
    preparation: &NativePreparationRepository,
    repository: &NativeSourceRepository,
    reservation: &NativeReservedGameSource,
    material: OpeningMaterial,
) -> Result<Option<Uuid>, Box<dyn Error>> {
    let meta = reservation.metadata();
    let game = meta.game_id;
    if !material.ready {
        return Ok(None);
    }
    let Some(format) = manifest.reserved_format(preparation, meta)? else {
        return Ok(None);
    };
    let context = material
        .context_id
        .filter(|id| !id.is_nil())
        .ok_or_else(invalid)?;
    let first = material.first_seat_id.ok_or_else(invalid)?;
    let seeds = [
        material.seed_a.ok_or_else(invalid)?,
        material.seed_b.ok_or_else(invalid)?,
    ];
    let mut shuffle_steps = 0usize;
    let mut largest = 0u64;
    let allow_custom =
        meta.allow_custom_cards && meta.mode == crate::decks::PlayMode::Open && !meta.competitive;
    if meta.is_custom_playtest {
        let entropy = opening_entropy(game, context, seeds, 1024, 60)?;
        let root = crate::native_game::initial_source::prepare_custom_playtest_opening(
            context,
            &runtime.programs,
            reservation,
            first,
            entropy,
            None,
        )?;
        runtime.accept_prepared_opening(
            repository,
            reservation,
            owner,
            context,
            root.with_entropy_reserve(seeds)?,
            "native-custom-playtest-opening-v1",
        )?;
        return Ok(Some(context));
    }
    for seat in &meta.seats {
        let (deck_size, _) = runtime.programs.inspect_selected_match_deck_with_custom(
            format,
            &seat.entries,
            &seat.custom_entries,
            allow_custom,
        )?;
        largest = largest.max(u64::from(deck_size));
        shuffle_steps += deck_size.saturating_sub(1) as usize;
    }
    let shuffles = 1 + spellwake_engine::opening::HAND_SIZE + usize::from(meta.seats.len() > 2);
    let required = (shuffle_steps * shuffles).min(8192).max(shuffle_steps);
    let entropy = opening_entropy(
        game,
        context,
        seeds,
        required + meta.variant_entropy_words(),
        meta.entropy_bound(largest),
    )?;
    let root =
        runtime
            .programs
            .prepare_reserved_opening(context, reservation, format, first, entropy)?;
    runtime.accept_prepared_opening(
        repository,
        reservation,
        owner,
        context,
        root.with_entropy_reserve(seeds)?,
        "native-constructed-opening-v1",
    )?;
    Ok(Some(context))
}

fn opening_entropy(
    game: Uuid,
    context: Uuid,
    seeds: [Uuid; 2],
    required: usize,
    largest: u64,
) -> Result<Vec<NativeRevision>, NativeSourceError> {
    let prefix = Sha256::new()
        .chain_update(b"spellwake-native-opening-entropy-v1")
        .chain_update(game.as_bytes())
        .chain_update(context.as_bytes())
        .chain_update(seeds[0].as_bytes())
        .chain_update(seeds[1].as_bytes());
    let mut words = Vec::with_capacity(required);
    let mut guaranteed = 0;
    for counter in 0..16_384_u32 {
        let block = prefix
            .clone()
            .chain_update(counter.to_be_bytes())
            .finalize();
        for word in block.as_slice().as_chunks::<8>().0 {
            let value = u64::from_be_bytes(*word);
            words.push(NativeRevision::from(value));
            guaranteed += usize::from(value <= u64::MAX - largest);
            if guaranteed >= required {
                return Ok(words);
            }
        }
    }
    Err(invalid())
}
