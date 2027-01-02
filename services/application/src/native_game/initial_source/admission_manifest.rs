//! Server-selected admission for one accepted application release and legality snapshot.
use super::*;
use crate::actor::ActorError;
use crate::decks::PlayMode;
use crate::native_game::preparation_source::NativePreparationRepository;
use crate::price_source::EvidenceHash;
use std::collections::BTreeSet;
use std::path::Path;

// Bound startup memory for untrusted input and match the publication RPC limit.
// Reject oversized manifests in full. The manifest supplies the actual card count.
const MAX_MANIFEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_APPROVED_CARDS: usize = 50_000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TablePolicy {
    mode: crate::decks::PlayMode,
    structure: crate::rooms::configuration::MatchStructure,
    competitive: bool,
    controllers: Vec<crate::match_history::ControllerKind>,
    ai_seats: Option<u8>,
    between_game_seconds: Option<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    format_id: Uuid,
    format_key: String,
    profile_id: Uuid,
    profile_revision: String,
    profile_rules: String,
    profile_evidence: EvidenceHash,
    table_policy: Option<TablePolicy>,
    minimum_seats: crate::amount::Amount,
    seat_capacity: crate::amount::Amount,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AdmissionManifest {
    schema: String,
    release_id: Uuid,
    #[serde(skip)]
    pin: Option<EvidenceHash>,
    legality_revision_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    profiles: Vec<Profile>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    cards: Vec<ApprovedCard>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApprovedCard {
    oracle_id: Uuid,
    definition_revision_id: Uuid,
    program: EvidenceHash,
    #[serde(rename = "behaviorEvidence")]
    behavior_evidence: EvidenceHash,
    // Old pinned manifests have no per-card Standard decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    standard_legal: Option<bool>,
}

/// Returns `true` for all 14 1v1 Constructed formats supported by `AdmissionManifest`.
pub(super) fn is_1v1_constructed_format(key: &str) -> bool {
    matches!(
        key,
        "standard"
            | "pioneer"
            | "modern"
            | "legacy"
            | "vintage"
            | "pauper"
            | "premodern"
            | "penny"
            | "oldschool"
            | "pre-fire-modern"
            | "crucible"
            | "canadian-highlander"
            | "duel"
            | "tlr"
    )
}

/// Returns `true` for multiplayer command-zone formats handled via `AdmissionManifest`.
pub(super) fn is_command_zone_multiplayer_format(key: &str) -> bool {
    matches!(key, "predh" | "paupercommander" | "oathbreaker")
}

/// Returns `true` for all non-Commander Constructed formats supported by `AdmissionManifest`.
pub(super) fn is_constructed_manifest_format(key: &str) -> bool {
    is_1v1_constructed_format(key) || is_command_zone_multiplayer_format(key)
}

/// Returns `true` for 1v1 formats that start with a commander in the command zone.
pub(super) fn is_command_zone_1v1_format(key: &str) -> bool {
    matches!(key, "duel" | "tlr")
}

/// Returns `true` for any Constructed format in `AdmissionManifest` that uses the command zone.
pub(super) fn is_command_zone_constructed_format(key: &str) -> bool {
    is_command_zone_1v1_format(key) || is_command_zone_multiplayer_format(key)
}

/// Returns `true` for Limited formats supported by `AdmissionManifest`.
pub(super) fn is_limited_manifest_format(key: &str) -> bool {
    matches!(key, "draft" | "sealed" | "cube")
}

fn revision_variant_matches(rev: &str, profile_key: Option<&str>, seat_count: u8) -> bool {
    let has_multiplayer_tag = |r: &str| {
        r.contains("-2hg-")
            || r.contains("-3hg-")
            || r.contains("-ffa-")
            || r.contains("-emperor-")
            || r.contains("-archenemy-")
            || r.contains("-kingdoms-")
            || r.contains("-teams-")
            || r.contains("-alternating-teams-")
    };
    match profile_key {
        Some("two_headed_giant") => seat_count == 4 && rev.contains("-2hg-"),
        Some("three_headed_giant") => seat_count == 6 && rev.contains("-3hg-"),
        Some("emperor") => seat_count == 6 && rev.contains("-emperor-"),
        Some("archenemy") => seat_count == 4 && rev.contains("-archenemy-"),
        Some("kingdoms") => (5..=6).contains(&seat_count) && rev.contains("-kingdoms-"),
        Some("teams") => {
            (2..=6).contains(&seat_count)
                && rev.contains("-teams-")
                && !rev.contains("-alternating-teams-")
        }
        Some("alternating_teams") => {
            (2..=6).contains(&seat_count) && rev.contains("-alternating-teams-")
        }
        Some("free_for_all") => (3..=6).contains(&seat_count) && rev.contains("-ffa-"),
        Some("duel_1v1") => seat_count == 2 && !has_multiplayer_tag(rev),
        Some(_) => false,
        None => {
            if seat_count > 2 {
                rev.contains("-ffa-")
            } else {
                !has_multiplayer_tag(rev)
            }
        }
    }
}

/// Internal diagnostics. Only explicit human deck-rule failures are client conflicts.
#[derive(Debug)]
pub(crate) enum EventStartError {
    Rejected(&'static str),
    Source(preparation_source::NativePreparationError),
}

impl From<(&'static str, NativeInitialError)> for EventStartError {
    fn from((reason, _): (&'static str, NativeInitialError)) -> Self {
        Self::Rejected(reason)
    }
}

impl AdmissionManifest {
    pub(crate) fn release_id(&self) -> Uuid {
        self.release_id
    }

    pub(crate) fn legality_revision_id(&self) -> Uuid {
        self.legality_revision_id
    }

    /// Returns `true` when the admission manifest includes the official card's Oracle ID.
    pub(crate) fn has_approved_oracle(&self, oracle: &OracleId) -> bool {
        let Ok(uuid) = Uuid::parse_str(oracle.as_str()) else {
            return false;
        };
        self.cards.iter().any(|card| card.oracle_id == uuid)
    }

    /// Player-created single games require a scoped, noncompetitive BO1 profile.
    /// Command-zone variants cannot be opened by the constructed engine yet.
    #[cfg(test)]
    pub(crate) fn single_match_profile(
        &self,
        key: &str,
        mode: PlayMode,
        ai_count: u8,
    ) -> Option<Uuid> {
        self.single_match_profile_for_table(key, mode, ai_count, 2, None)
    }

    /// Select a noncompetitive BO1 profile matching format, play mode, AI count,
    /// total seat count, and optional table profile key.
    pub(crate) fn single_match_profile_for_table(
        &self,
        key: &str,
        mode: PlayMode,
        ai_count: u8,
        seat_count: u8,
        profile_key: Option<&str>,
    ) -> Option<Uuid> {
        let constructed_ok = is_constructed_manifest_format(key);
        let limited_ok = is_limited_manifest_format(key);
        if !constructed_ok && !limited_ok {
            return None;
        }
        if is_command_zone_1v1_format(key)
            && (seat_count != 2 || !matches!(profile_key, None | Some("duel_1v1")))
        {
            return None;
        }
        let target_seats = crate::amount::Amount::from(u64::from(seat_count));
        let mut best: Option<(Uuid, u8)> = None;
        for profile in &self.profiles {
            let Some(policy) = profile.table_policy.as_ref() else {
                continue;
            };
            if profile.format_key != key
                || policy.mode != mode
                || policy.competitive
                || policy.structure != crate::rooms::configuration::MatchStructure::Bo1
                || target_seats < profile.minimum_seats
                || target_seats > profile.seat_capacity
                || !revision_variant_matches(
                    profile.profile_revision.as_str(),
                    profile_key,
                    seat_count,
                )
            {
                continue;
            }
            let (ai_ok, specificity) = match policy.ai_seats {
                Some(expected) => (expected == ai_count, 2u8),
                None => {
                    let allows_human = policy
                        .controllers
                        .contains(&crate::match_history::ControllerKind::Human);
                    let allows_ai = policy
                        .controllers
                        .contains(&crate::match_history::ControllerKind::Ai);
                    if allows_human && allows_ai {
                        (ai_count < seat_count, 1u8)
                    } else if allows_human {
                        (ai_count == 0, 2u8)
                    } else {
                        (false, 0u8)
                    }
                }
            };
            if ai_ok && best.is_none_or(|(_, prev)| specificity > prev) {
                best = Some((profile.profile_id, specificity));
            }
        }
        best.map(|(id, _)| id)
    }

    /// Re-bind an accepted Constructed/Limited AdmissionManifest to the live
    /// DynamicCatalog program source when dynamic rules refresh is active,
    /// mirroring `CommanderRelease::refresh_dynamic`.
    pub(in crate::native_game) fn refresh_dynamic(
        &mut self,
        backend: &crate::native_game::dynamic_boot::DynamicBoot<'_>,
        source: &NativeProgramSource,
    ) -> Result<(), &'static str> {
        use serde_json::json;

        if source.pool != NativeProgramPool::DynamicCatalog {
            return Err("not_a_dynamic_catalog");
        }
        if self.schema != "spellwake-accepted-constructed-v2" {
            return Ok(());
        }
        let parent = self.release_id;
        let evidence = self
            .pin
            .as_ref()
            .ok_or("unverified_parent")?
            .as_str()
            .to_owned();
        let mut updated = Vec::with_capacity(self.cards.len());
        let mut seen = BTreeSet::new();
        let mut programs_changed = false;
        for card in &self.cards {
            let oracle =
                OracleId::try_from(card.oracle_id.to_string()).map_err(|_| "invalid_oracle")?;
            let refs = source
                .card_source_refs(&oracle)
                .map_err(|_| "constructed_program_loss")?;
            if refs.program_ref != card.program {
                programs_changed = true;
            }
            seen.insert(card.oracle_id);
            updated.push(ApprovedCard {
                oracle_id: card.oracle_id,
                definition_revision_id: card.definition_revision_id,
                program: refs.program_ref.clone(),
                behavior_evidence: refs.program_ref,
                standard_legal: Some(source.standard_legal(&oracle)),
            });
        }
        // Pull newly compiled DynamicCatalog cards (including newly restored paper-legal cards)
        // into the dynamic Constructed/Limited release, mirroring `CommanderRelease::refresh_dynamic`.
        if let Some(inventory) = source.commander_inventory.as_ref() {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Addition {
                definition_revision_id: Uuid,
                #[serde(rename = "printingId")]
                _printing_id: Uuid,
            }
            let mut program_by_id = std::collections::BTreeMap::new();
            for card in &inventory.cards {
                let Some(raw) = card.oracle_id.as_ref() else {
                    continue;
                };
                let Ok(oracle) = OracleId::try_from(raw.clone()) else {
                    continue;
                };
                let Ok(id) = Uuid::parse_str(raw) else {
                    continue;
                };
                if seen.contains(&id) {
                    continue;
                }
                if let Ok(refs) = source.card_source_refs(&oracle) {
                    program_by_id.insert(id, (refs.program_ref, source.standard_legal(&oracle)));
                }
            }
            let addition_ids: Vec<Uuid> = program_by_id.keys().copied().collect();
            for chunk in addition_ids.chunks(500) {
                let matches: std::collections::BTreeMap<Uuid, Addition> = backend
                    .rpc(
                        "dynamic_commander_additions",
                        &json!({ "p_oracles": chunk }),
                    )
                    .map_err(|err| {
                        tracing::error!(
                            error = %err.safe_tag(),
                            parent = %parent,
                            "dynamic_commander_additions RPC failed for Constructed"
                        );
                        "constructed_additions_unavailable"
                    })?;
                for id in chunk {
                    if let (Some(binding), Some((prog, standard_legal))) =
                        (matches.get(id), program_by_id.remove(id))
                        && updated.len() < 50_000
                    {
                        programs_changed = true;
                        updated.push(ApprovedCard {
                            oracle_id: *id,
                            definition_revision_id: binding.definition_revision_id,
                            program: prog.clone(),
                            behavior_evidence: prog,
                            standard_legal: Some(standard_legal),
                        });
                    }
                }
            }
            updated.sort_by_key(|c| c.oracle_id);
        }
        let kernel = format!("sha256:{}", native_runtime_identity());
        let rules = hash_text(source.vocabulary.rules_sha256());
        let source_id = source.identity();
        let successor = dynamic_constructed_release_id(
            parent,
            &evidence,
            &kernel,
            source_id.as_str(),
            rules.as_str(),
            self.legality_revision_id,
        );
        if !programs_changed && successor == parent {
            return Ok(());
        }
        self.cards = updated;
        self.release_id = successor;
        let bytes = serde_json::to_vec(&self).map_err(|_| "invalid_manifest")?;
        let pin = digest(&bytes);
        let verified = Self::verified(&bytes, pin.as_str()).map_err(|_| "invalid_manifest")?;
        let result: String = backend
            .register(
                "register_dynamic_constructed_release",
                &json!({
                    "p_parent": parent,
                    "p_evidence": evidence,
                    "p_kernel": kernel,
                    "p_rules": rules,
                    "p_source": source_id,
                    "p_manifest": std::str::from_utf8(&bytes).map_err(|_| "invalid_manifest")?,
                }),
            )
            .map_err(|err| {
                tracing::error!(
                    error = %err.safe_tag(),
                    parent = %parent,
                    successor = %successor,
                    "register_dynamic_constructed_release RPC failed"
                );
                "constructed_registration_failed"
            })?;
        if result != pin.as_str() {
            return Err("constructed_evidence_mismatch");
        }
        *self = verified;
        Ok(())
    }

    /// Select the bound profile ID and match structure for a non-Commander tournament pairing.
    #[cfg(test)]
    pub(crate) fn select_profile_for_event(
        &self,
        format_key: &str,
        mode: PlayMode,
        competitive: bool,
        has_ai: bool,
    ) -> Option<(Uuid, crate::rooms::configuration::MatchStructure)> {
        self.select_profile_for_event_with_variant(format_key, mode, competitive, has_ai, None)
    }

    /// Select the bound profile ID and match structure for a non-Commander tournament pairing,
    /// honoring 2HG (`two_headed_giant`) and 3HG (`three_headed_giant`) team tournaments.
    pub(crate) fn select_profile_for_event_with_variant(
        &self,
        format_key: &str,
        mode: PlayMode,
        competitive: bool,
        has_ai: bool,
        profile_key: Option<&str>,
    ) -> Option<(Uuid, crate::rooms::configuration::MatchStructure)> {
        let target_seats: u8 = match profile_key {
            Some("two_headed_giant") => 4,
            Some("three_headed_giant") => 6,
            _ => 2,
        };
        let effective_key = match profile_key {
            Some("two_headed_giant" | "three_headed_giant") => profile_key,
            _ => Some("duel_1v1"),
        };
        let seats_amount = crate::amount::Amount::from(u64::from(target_seats));
        let controller_ok = |policy: &TablePolicy| {
            if has_ai {
                policy
                    .controllers
                    .contains(&crate::match_history::ControllerKind::Ai)
                    && policy
                        .controllers
                        .contains(&crate::match_history::ControllerKind::Human)
            } else {
                policy
                    .controllers
                    .contains(&crate::match_history::ControllerKind::Human)
                    && policy.ai_seats.is_none()
            }
        };
        let mut best: Option<(Uuid, crate::rooms::configuration::MatchStructure, u8)> = None;
        for profile in &self.profiles {
            if profile.format_key != format_key
                || seats_amount < profile.minimum_seats
                || seats_amount > profile.seat_capacity
                || !revision_variant_matches(
                    profile.profile_revision.as_str(),
                    effective_key,
                    target_seats,
                )
            {
                continue;
            }
            let (structure, rank) = match &profile.table_policy {
                Some(policy) => {
                    if policy.mode != mode
                        || policy.competitive != competitive
                        || !controller_ok(policy)
                    {
                        continue;
                    }
                    // Prefer BO3 for competitive 1v1 when bound, otherwise BO1.
                    let pref = match (competitive, policy.structure) {
                        (true, crate::rooms::configuration::MatchStructure::Bo3) => 2,
                        (_, crate::rooms::configuration::MatchStructure::Bo1) => 1,
                        _ => 0,
                    };
                    (policy.structure, pref)
                }
                None => (crate::rooms::configuration::MatchStructure::Bo1, 1),
            };
            if best.is_none_or(|(_, _, prev)| rank > prev) {
                best = Some((profile.profile_id, structure, rank));
            }
        }
        best.map(|(id, structure, _)| (id, structure))
    }

    /// Prepare `start_room_match` qualification & seat deck inputs for a non-Commander
    /// tournament pairing whose backing room is already in `countdown` with all seats ready.
    pub(crate) fn prepare_event_start(
        &self,
        repo: &NativePreparationRepository,
        programs: &NativeProgramSource,
        observation: &preparation_source::NativeRoomSource,
    ) -> Result<(String, serde_json::Value), EventStartError> {
        self.prepare_event_start_diagnostic(repo, programs, observation, None)
    }

    pub(crate) fn prepare_event_start_with_custom_plugin(
        &self,
        repo: &NativePreparationRepository,
        programs: &NativeProgramSource,
        observation: &preparation_source::NativeRoomSource,
        set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
    ) -> Result<Option<(String, serde_json::Value)>, preparation_source::NativePreparationError>
    {
        match self.prepare_event_start_diagnostic(repo, programs, observation, set_plugin) {
            Ok(inputs) => Ok(Some(inputs)),
            Err(EventStartError::Rejected(_)) => Ok(None),
            Err(EventStartError::Source(error)) => Err(error),
        }
    }

    fn event_start_profile(
        &self,
        repo: &NativePreparationRepository,
        observation: &preparation_source::NativeRoomSource,
    ) -> Result<&Profile, EventStartError> {
        use EventStartError::Rejected;
        let t = observation.terms();
        if t.legality_revision_id != self.legality_revision_id {
            return Err(Rejected("legality_mismatch"));
        }
        let p = self
            .bound_profile(repo, t.room.format_id, &t.profile, &t.release)
            .map_err(EventStartError::Source)?
            .ok_or(Rejected("profile_or_release_mismatch"))?;
        if t.room.state != "countdown"
            || t.slots.len() < 2
            || t.slots.iter().any(|slot| !slot.ready)
        {
            return Err(Rejected("room_not_ready"));
        }
        if p.table_policy.as_ref().is_some_and(|table| {
            let ai = t
                .slots
                .iter()
                .filter(|s| s.controller_kind == crate::match_history::ControllerKind::Ai)
                .count();
            let ai_mismatch = match table.ai_seats {
                Some(expected) => ai != usize::from(expected),
                None => {
                    table
                        .controllers
                        .contains(&crate::match_history::ControllerKind::Human)
                        && ai >= t.slots.len()
                }
            };
            ai_mismatch
                || table.mode != t.room.mode
                || table.structure != t.room.structure
                || table.competitive != t.room.competitive
                || t.slots
                    .iter()
                    .any(|slot| !table.controllers.contains(&slot.controller_kind))
        }) {
            return Err(Rejected("table_policy_mismatch"));
        }
        for slot in &t.slots {
            let Some(entries) = slot.entries.as_deref() else {
                return Err(Rejected(match slot.controller_kind {
                    crate::match_history::ControllerKind::Ai => "ai_deck_unavailable",
                    crate::match_history::ControllerKind::Human => "human_deck_unavailable",
                }));
            };
            if !self.check_entries(entries) {
                return Err(Rejected("card_binding_mismatch"));
            }
        }
        Ok(p)
    }

    pub(crate) fn prepare_event_start_diagnostic(
        &self,
        repo: &NativePreparationRepository,
        programs: &NativeProgramSource,
        observation: &preparation_source::NativeRoomSource,
        set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
    ) -> Result<(String, serde_json::Value), EventStartError> {
        let p = self.event_start_profile(repo, observation)?;
        let t = observation.terms();
        let qualification_ref = programs.constructed_room_reference_with_custom_plugin(
            observation,
            &p.format_key,
            set_plugin,
        )?;
        let mut inputs = Vec::with_capacity(t.slots.len());
        for slot in &t.slots {
            let Some(revision_id) = slot.selected_revision_id else {
                return Err(EventStartError::Rejected("missing_revision"));
            };
            let snap_digest = digest(
                format!(
                    "spellwake-event-deck-snapshot-v1/{}/{}/{}",
                    observation.source_hash(),
                    slot.slot_id,
                    revision_id
                )
                .as_bytes(),
            );
            inputs.push(serde_json::json!({
                "slotId": slot.slot_id,
                "revisionId": revision_id,
                "snapshotRef": snap_digest.as_str(),
            }));
        }
        Ok((qualification_ref, serde_json::Value::Array(inputs)))
    }

    pub(crate) fn from_env() -> Result<Option<Self>, ActorError> {
        let file = std::env::var_os("SPELLWAKE_NATIVE_ADMISSION_MANIFEST");
        let pin = std::env::var_os("SPELLWAKE_NATIVE_ADMISSION_MANIFEST_SHA256");
        match (file, pin) {
            (None, None) => Ok(None),
            (Some(file), Some(pin)) => {
                let bytes = crate::catalogue_source::read_bounded(
                    Path::new(&file),
                    MAX_MANIFEST_BYTES as u64,
                )
                .map_err(|_| ActorError::Configuration)?;
                Self::verified(&bytes, pin.to_str().ok_or(ActorError::Configuration)?).map(Some)
            }
            _ => Err(ActorError::Configuration),
        }
    }

    pub(super) fn from_bytes(bytes: &[u8], expected: &str) -> Result<Self, ActorError> {
        Self::verified(bytes, expected)
    }

    fn verified(bytes: &[u8], expected: &str) -> Result<Self, ActorError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(ActorError::Configuration);
        }
        let pin = digest(bytes);
        if pin.as_str() != expected {
            return Err(ActorError::Configuration);
        }
        let mut manifest: Self =
            crate::decode_wire_object(bytes).map_err(|_| ActorError::Configuration)?;
        let mut profiles = BTreeSet::new();
        let scoped = manifest.schema == "spellwake-accepted-constructed-v2";
        if (!scoped && manifest.schema != "spellwake-accepted-constructed-v1")
            || manifest.release_id.is_nil()
            || manifest.legality_revision_id.is_nil()
            || manifest.profiles.is_empty()
            || manifest.cards.is_empty()
            || manifest.cards.len() > MAX_APPROVED_CARDS
            || !manifest.profiles.iter().all(|p| {
                !p.format_id.is_nil()
                    && !p.profile_id.is_nil()
                    && (is_constructed_manifest_format(p.format_key.as_str())
                        || is_limited_manifest_format(p.format_key.as_str()))
                    && !p.profile_rules.is_empty()
                    && !p.profile_revision.is_empty()
                    && p.table_policy.is_some() == scoped
                    && (!is_limited_manifest_format(p.format_key.as_str())
                        || p.table_policy.as_ref().is_some_and(|policy| {
                            if policy.mode == crate::decks::PlayMode::Open {
                                policy.structure == crate::rooms::configuration::MatchStructure::Bo1
                                    && !policy.competitive
                                    && policy
                                        .controllers
                                        .contains(&crate::match_history::ControllerKind::Human)
                            } else {
                                policy.mode == crate::decks::PlayMode::Collection
                                    && (!policy.competitive
                                        || policy.controllers
                                            == [crate::match_history::ControllerKind::Human])
                            }
                        }))
                    && (!is_command_zone_1v1_format(p.format_key.as_str())
                        || (p.minimum_seats == crate::amount::Amount::from(2)
                            && p.seat_capacity == crate::amount::Amount::from(2)))
                    && p.table_policy.as_ref().is_none_or(|policy| {
                        !(policy.competitive && policy.mode != crate::decks::PlayMode::Collection)
                    })
                    && p.minimum_seats >= crate::amount::Amount::from(2)
                    && p.minimum_seats <= p.seat_capacity
                    && p.seat_capacity <= crate::amount::Amount::from(6)
                    && p.table_policy.as_ref().is_none_or(|table| {
                        table.between_game_seconds.is_none_or(|seconds| {
                            (1..=86400).contains(&seconds)
                                && table.structure
                                    == crate::rooms::configuration::MatchStructure::Bo3
                        }) && !table.controllers.is_empty()
                            && table.controllers.len() <= 2
                            && if table.controllers == [crate::match_history::ControllerKind::Ai] {
                                p.format_key == "crucible"
                                    && !table.competitive
                                    && table.mode == PlayMode::Open
                                    && table.structure
                                        == crate::rooms::configuration::MatchStructure::Bo1
                                    && table.ai_seats == Some(2)
                                    && p.minimum_seats == crate::amount::Amount::from(2)
                                    && p.seat_capacity == p.minimum_seats
                            } else if table.controllers.len() == 1 {
                                table.controllers[0] == crate::match_history::ControllerKind::Human
                                    && table.ai_seats.is_none()
                            } else {
                                table.controllers[0] != table.controllers[1]
                                    && match table.ai_seats {
                                        Some(n) => {
                                            p.minimum_seats == p.seat_capacity
                                                && n > 0
                                                && crate::amount::Amount::from(u64::from(n))
                                                    < p.seat_capacity
                                        }
                                        None => !table.competitive
                                            && table.structure
                                                == crate::rooms::configuration::MatchStructure::Bo1,
                                    }
                            }
                    })
                    && profiles.insert((p.format_id, p.profile_id))
            })
            || manifest
                .cards
                .iter()
                .any(|card| card.oracle_id.is_nil() || card.definition_revision_id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        // The byte digest authenticates the original order. The sorted entries
        // give every admission the same immutable lookup without rebuilding it.
        manifest.cards.sort_unstable_by_key(|card| card.oracle_id);
        if manifest
            .cards
            .windows(2)
            .any(|pair| pair[0].oracle_id == pair[1].oracle_id)
        {
            return Err(ActorError::Configuration);
        }
        manifest.pin = Some(pin);
        Ok(manifest)
    }

    // Every approval is in the pinned manifest. Caller-supplied bytes never select
    // a release, a format, a card program, or the evidence behind that program.
    fn check_entries(&self, entries: &[preparation_source::PreparationEntry]) -> bool {
        entries.iter().all(|e| {
            let oracle_raw = e
                .oracle_ref
                .as_str()
                .strip_prefix("scryfall:oracle:")
                .unwrap_or(e.oracle_ref.as_str());
            Uuid::parse_str(oracle_raw)
                .ok()
                .and_then(|id| self.approved_card(id))
                .is_some_and(|card| {
                    card.definition_revision_id == e.definition_revision_id
                        && card.program.as_str() == e.program_ref.as_str()
                        && (e.definition_revision_ref.as_str().starts_with("catalogue:")
                            || e.definition_revision_ref.as_str().starts_with("oracle:"))
                })
        })
    }

    fn approved_card(&self, oracle: Uuid) -> Option<&ApprovedCard> {
        let index = self
            .cards
            .binary_search_by_key(&oracle, |card| card.oracle_id)
            .ok()?;
        self.cards.get(index)
    }

    fn bound_profile(
        &self,
        repo: &NativePreparationRepository,
        format: Uuid,
        profile: &preparation_source::PreparationProfile,
        release: &preparation_source::PreparationRelease,
    ) -> Result<Option<&Profile>, preparation_source::NativePreparationError> {
        let Some(bound) = self
            .profiles
            .iter()
            .find(|p| p.format_id == format && p.profile_id == profile.id)
        else {
            return Ok(None);
        };
        if self.release_id != release.id
            || self.pin.as_ref().map(EvidenceHash::as_str) != Some(release.evidence_ref.as_str())
            || profile.qualification_ref.as_str() != bound.profile_evidence.as_str()
            || profile.revision_ref.as_str() != bound.profile_revision
            || profile.rules_ref.as_str() != bound.profile_rules
            || profile.seat_capacity != bound.seat_capacity
            || profile.minimum_seats != bound.minimum_seats
            || repo.constructed_format_key(format)? != bound.format_key
        {
            return Ok(None);
        }
        Ok(Some(bound))
    }

    pub(crate) fn reserved_format(
        &self,
        repo: &NativePreparationRepository,
        source: &preparation_source::NativeReservedGameMetadata,
    ) -> Result<Option<&str>, preparation_source::NativePreparationError> {
        let Some(profile) =
            self.bound_profile(repo, source.format_id, &source.profile, &source.release)?
        else {
            return Ok(None);
        };
        let ai = source
            .seats
            .iter()
            .filter(|seat| seat.controller_kind == crate::match_history::ControllerKind::Ai)
            .count();
        if source.legality_revision_id != self.legality_revision_id
            || !source
                .seats
                .iter()
                .all(|seat| self.check_entries(&seat.entries))
            || profile.table_policy.as_ref().is_some_and(|policy| {
                let ai_mismatch = match policy.ai_seats {
                    Some(expected) => usize::from(expected) != ai,
                    None => {
                        policy
                            .controllers
                            .contains(&crate::match_history::ControllerKind::Human)
                            && ai >= source.seats.len()
                    }
                };
                policy.mode != source.mode
                    || policy.competitive != source.competitive
                    || policy.structure != source.structure
                    || ai_mismatch
                    || source
                        .seats
                        .iter()
                        .any(|seat| !policy.controllers.contains(&seat.controller_kind))
            })
        {
            return Ok(None);
        }
        Ok(Some(&profile.format_key))
    }

    pub(crate) fn prepare_between(
        &self,
        repo: &NativePreparationRepository,
        programs: &NativeProgramSource,
        original: &crate::qualified_intents::BetweenGameIntent,
        owner: &crate::qualified_intents::BetweenDecisionOwner,
        account: Uuid,
    ) -> Result<Option<serde_json::Value>, preparation_source::NativePreparationError> {
        let Some((selection, hash)) = self.between_selection(repo, programs, original)? else {
            return Ok(None);
        };
        let Ok(prepared) =
            crate::qualified_intents::PreparedBetweenGame::new(original, account, owner, selection)
        else {
            return Ok(None);
        };
        Ok(Some(Self::between_payload(prepared.source(), &hash)))
    }

    pub(crate) fn between_payload(
        reply: &crate::deadline_ports::BetweenGameReply,
        hash: &str,
    ) -> serde_json::Value {
        serde_json::json!({
            "version": "native-between-prepared-v1",
            "sourceHash": hash,
            "replyRef": reply.reply_ref.as_str(),
            "qualificationRef": reply.qualification_ref.as_str()
        })
    }

    pub(crate) fn between_selection(
        &self,
        repo: &NativePreparationRepository,
        programs: &NativeProgramSource,
        original: &crate::qualified_intents::BetweenGameIntent,
    ) -> Result<
        Option<(crate::deadline_ports::BetweenGameReply, String)>,
        preparation_source::NativePreparationError,
    > {
        use crate::deadline_ports::BetweenGameReply;
        let Some(observation) = repo.between(
            original.decision_id,
            &original.expected_revision,
            original.selected_revision_id,
        )?
        else {
            return Ok(None);
        };
        let terms = observation.terms();
        if terms.r#match.legality_revision_id != self.legality_revision_id {
            return Ok(None);
        }
        let Some(profile) = self.bound_profile(
            repo,
            terms.r#match.format_id,
            &terms.profile,
            &terms.release,
        )?
        else {
            return Ok(None);
        };
        let allow_custom = terms.r#match.allow_custom_cards && terms.r#match.mode == PlayMode::Open;
        if profile.table_policy.as_ref().is_some_and(|table| {
            table.mode != terms.r#match.mode || table.structure != terms.r#match.structure
        }) || !self.check_entries(&terms.entries)
            || programs
                .verify_constructed_release_content_with_custom(
                    &terms.release,
                    &terms.entries,
                    &terms.custom_entries,
                )
                .is_err()
            || programs
                .inspect_selected_match_deck_with_custom(
                    &profile.format_key,
                    &terms.entries,
                    &terms.custom_entries,
                    allow_custom,
                )
                .is_err()
        {
            return Ok(None);
        }
        let hash = observation.source_hash();
        let reply = format!("native-between-reply-v1/{hash}").parse();
        let qualification = format!(
            "native-constructed-between-v1/{}/{hash}",
            profile.format_key
        )
        .parse();
        let (Ok(reply_ref), Ok(qualification_ref)) = (reply, qualification) else {
            return Ok(None);
        };
        let selection = BetweenGameReply {
            decision_id: terms.decision.id,
            basis: terms.r#match.revision.clone(),
            selected_revision_id: terms.selected_revision_id,
            request_id: original.request_id,
            reply_ref,
            qualification_ref,
        };
        Ok(Some((selection, hash.to_owned())))
    }

    pub(crate) fn prepare_room(
        &self,
        repo: &NativePreparationRepository,
        programs: &NativeProgramSource,
        room: Uuid,
        original: &crate::qualified_intents::RoomAdmissionIntent,
        actor: Uuid,
        countdown: bool,
    ) -> Result<Option<serde_json::Value>, preparation_source::NativePreparationError> {
        let Some(observation) = repo.room(
            room,
            &original.expected_revision,
            self.release_id,
            self.legality_revision_id,
        )?
        else {
            return Ok(None);
        };
        let t = observation.terms();
        let Some(slot) = t.slots.iter().find(|s| {
            s.account_id == Some(actor)
                && s.controller_kind == crate::match_history::ControllerKind::Human
        }) else {
            return Ok(None);
        };
        // The locked countdown writer records host-authority failures for seated callers.
        let Some(p) = self.bound_profile(repo, t.room.format_id, &t.profile, &t.release)? else {
            return Ok(None);
        };
        if p.table_policy.as_ref().is_some_and(|table| {
            let ai = t
                .slots
                .iter()
                .filter(|s| s.controller_kind == crate::match_history::ControllerKind::Ai)
                .count();
            let roster_exceeded = table.ai_seats.is_some_and(|expected| {
                ai > usize::from(expected)
                    || crate::amount::Amount::from(
                        (t.slots.len() - ai) as u64 + u64::from(expected),
                    ) > p.seat_capacity
            });
            roster_exceeded
                || table.mode != t.room.mode
                || table.structure != t.room.structure
                || table.competitive != t.room.competitive
                || t.slots
                    .iter()
                    .any(|slot| !table.controllers.contains(&slot.controller_kind))
        }) || {
            let team_based =
                spellwake_engine::variants::TableVariant::from_profile_key(&t.profile.key)
                    .is_team_based();
            let distinct_teams: BTreeSet<&str> = t
                .slots
                .iter()
                .filter_map(|slot| slot.team_ref.as_ref().map(|r| r.as_str()))
                .collect();
            t.slots.iter().any(|slot| {
                (!team_based && slot.team_ref.is_some()) || (team_based && slot.team_ref.is_none())
            }) || (team_based && distinct_teams.len() < 2)
        } {
            return Ok(None);
        }
        let Some(selected) = slot.selected_revision_id else {
            return Ok(None);
        };
        let qualification = if countdown {
            if !t
                .slots
                .iter()
                .all(|s| s.entries.as_deref().is_some_and(|e| self.check_entries(e)))
            {
                return Ok(None);
            }
            programs
                .constructed_room_reference(&observation, &p.format_key)
                .ok()
        } else {
            let Some(entries) = slot.entries.as_deref() else {
                return Ok(None);
            };
            let custom_entries = slot.custom_entries.as_deref().unwrap_or(&[]);
            let allow_custom =
                t.room.allow_custom_cards && t.room.mode == PlayMode::Open && !t.room.competitive;
            if !self.check_entries(entries)
                || programs
                    .verify_constructed_release_content_with_custom(
                        &t.release,
                        entries,
                        custom_entries,
                    )
                    .is_err()
            {
                return Ok(None);
            }
            let Ok(counts) = programs.selected_match_deck_counts_with_custom(
                &p.format_key,
                entries,
                custom_entries,
                allow_custom,
            ) else {
                return Ok(None);
            };
            if counts.is_err() {
                return Ok(Some(serde_json::json!({
                    "version": "native-ready-rejected-v1",
                    "sourceHash": observation.source_hash(),
                    "releaseId": self.release_id,
                    "legalityRevisionId": self.legality_revision_id,
                    "qualificationRef": "native-ready-deck-rejected-v1",
                    "selectedRevisionId": selected,
                })));
            }
            serde_json::to_vec(&(
                "native-constructed-ready-v1",
                self.release_id,
                self.legality_revision_id,
                p.profile_id,
                p.format_id,
                &p.format_key,
                actor,
                selected,
                observation.source_hash(),
            ))
            .ok()
            .map(|material| {
                format!(
                    "native-constructed-ready-v1/{}/{}",
                    p.format_key,
                    digest(&material).as_str()
                )
            })
        };
        // A Ready that can complete or revise a countdown has two distinct
        // proofs: ownership of this deck and the executable roster as a whole.
        let full_room = if !countdown
            && !slot.ready
            && (t.room.state == "countdown"
                || t.slots.iter().all(|s| s.ready || s.slot_id == slot.slot_id))
            && t.slots
                .iter()
                .all(|s| s.entries.as_deref().is_some_and(|e| self.check_entries(e)))
        {
            programs
                .constructed_room_reference(&observation, &p.format_key)
                .ok()
        } else {
            None
        };
        Ok(qualification.map(|reference|{
            let mut prepared=serde_json::json!({"version":if countdown {"native-countdown-prepared-v1"} else {"native-ready-prepared-v1"},
                "sourceHash":observation.source_hash(),"releaseId":self.release_id,"legalityRevisionId":self.legality_revision_id,"qualificationRef":reference});
            if !countdown {prepared["selectedRevisionId"]=serde_json::json!(selected);}
            if let Some(full_room)=full_room {prepared["countdownQualificationRef"]=serde_json::json!(full_room);}
            prepared
        }))
    }
}

fn dynamic_constructed_release_id(
    parent: Uuid,
    evidence: &str,
    kernel: &str,
    source: &str,
    rules: &str,
    legality_revision_id: Uuid,
) -> Uuid {
    use sha2::{Digest, Sha256};

    let seed = Sha256::digest(format!(
        "dynamic-constructed-v3/{parent}/{evidence}/{kernel}/{source}/{rules}/{legality_revision_id}"
    ));
    let mut id = [0u8; 16];
    id.copy_from_slice(&seed[..16]);
    uuid::Builder::from_custom_bytes(id).into_uuid()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pauper_collection_event_binds_mixed_seats_and_reports_rejected_sources() {
        use crate::{
            backend::{BackendClient, BackendConfig},
            test_http::{Mock, Step},
        };
        let id = Uuid::from_u128;
        let evidence = digest(b"fixture");
        let bytes = serde_json::to_vec(&json!({
            "schema": "spellwake-accepted-constructed-v2",
            "releaseId": id(6), "legalityRevisionId": id(7),
            "profiles": [{
                "formatId": id(5), "formatKey": "pauper", "profileId": id(4),
                "profileRevision": "fixture:profile", "profileRules": "fixture:rules",
                "profileEvidence": evidence, "minimumSeats": "2", "seatCapacity": "2",
                "tablePolicy": {"mode":"collection","structure":"bo1","competitive":false,
                    "controllers":["human","ai"],"aiSeats":1}
            }],
            "cards": [{"oracleId": id(11), "definitionRevisionId": id(12),
                "program": evidence, "behaviorEvidence": evidence}]
        }))
        .unwrap();
        let pin = digest(&bytes);
        let manifest = AdmissionManifest::from_bytes(&bytes, pin.as_str()).unwrap();
        assert_eq!(
            manifest
                .select_profile_for_event("pauper", PlayMode::Collection, false, true)
                .unwrap()
                .0,
            id(4)
        );
        let mut room = preparation_source::room_fixture()["data"].take();
        let t = &mut room["terms"];
        t["profile"]["key"] = json!("duel_1v1");
        t["profile"]["qualificationRef"] = json!(evidence);
        t["release"]["evidenceRef"] = json!(pin);
        t["room"]["state"] = json!("countdown");
        t["room"]["countdownAt"] = json!("2026-12-01T00:00:00.000000Z");
        t["room"]["mode"] = json!("collection");
        let mut entries = t["slots"][0]["entries"].take();
        entries[0]["oracleRef"] = json!(format!("scryfall:oracle:{}", id(11)));
        entries[0]["definitionRevisionRef"] = json!(format!("oracle:{}", id(11)));
        entries[0]["programRef"] = json!(evidence);
        entries[0]["quantity"] = json!("60");
        for (index, slot) in t["slots"].as_array_mut().unwrap().iter_mut().enumerate() {
            slot["ready"] = json!(true);
            slot["sourceStatus"] = json!("available");
            slot["selectedRevisionId"] = json!(id(15 + index as u128));
            slot["entries"] = entries.clone();
        }
        let path = format!("/rest/v1/format?select=id%2Ckey%2Cname&id=eq.{}", id(5));
        let mock = Mock::new(vec![
            Step::get(path.clone(), 200, b"private detail".to_vec()),
            Step::get(
                path,
                200,
                serde_json::to_vec(&json!([{"id":id(5),"key":"pauper","name":"Pauper"}])).unwrap(),
            ),
        ]);
        let repo = NativePreparationRepository::new(
            BackendClient::new(
                BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
                "admission-test",
                std::time::Duration::from_secs(2),
            )
            .unwrap(),
        );
        let check = |raw, legality| {
            let observation = NativePreparationRepository::parse_room_source(
                raw,
                id(1),
                &crate::amount::Amount::from(0),
                id(6),
                legality,
            )
            .unwrap();
            manifest
                .event_start_profile(&repo, &observation)
                .map(|p| p.profile_id)
        };
        let mut stale = room.clone();
        stale["terms"]["legalityRevisionId"] = json!(id(30));
        assert!(matches!(
            check(stale, id(30)),
            Err(EventStartError::Rejected("legality_mismatch"))
        ));
        let source_error = check(room.clone(), id(7)).unwrap_err();
        assert!(matches!(source_error, EventStartError::Source(_)));
        assert!(!format!("{source_error:?}").contains("private detail"));
        assert_eq!(check(room.clone(), id(7)).unwrap(), id(4));
        let ai = &mut room["terms"]["slots"][1];
        ai["sourceStatus"] = json!("unsupported");
        ai["entries"] = serde_json::Value::Null;
        assert!(matches!(
            check(room, id(7)),
            Err(EventStartError::Rejected("ai_deck_unavailable"))
        ));
        assert_eq!(mock.finish().len(), 2);
    }

    #[test]
    fn dynamic_constructed_release_id_varies_with_kernel() {
        let parent = Uuid::nil();
        let legality = Uuid::from_u128(1);
        let base = dynamic_constructed_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-a",
            "sha256:source-a",
            "sha256:rules-a",
            legality,
        );
        let same = dynamic_constructed_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-a",
            "sha256:source-a",
            "sha256:rules-a",
            legality,
        );
        let different_kernel = dynamic_constructed_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-b",
            "sha256:source-a",
            "sha256:rules-a",
            legality,
        );
        assert_eq!(base, same);
        assert_ne!(base, different_kernel);
    }

    #[test]
    fn seven_format_manifest_accepts_private_bo1_profiles_and_excludes_commander() {
        let evidence = digest(b"fixture evidence");
        let profiles: Vec<_> = [
            "standard", "pioneer", "modern", "legacy", "vintage", "draft", "cube",
        ]
        .into_iter()
        .map(|format| {
            json!({
                "formatId": Uuid::new_v4(), "formatKey": format, "profileId": Uuid::new_v4(),
                "profileRevision": "fixture-v1", "profileRules": "human-open-bo1",
                "profileEvidence": evidence, "minimumSeats": "2", "seatCapacity": "2",
                "tablePolicy": {"mode": "open", "structure": "bo1", "competitive": false,
                                "controllers": ["human"]},
            })
        })
        .collect();
        let mut document = json!({
            "schema":"spellwake-accepted-constructed-v2", "releaseId":Uuid::new_v4(),
            "legalityRevisionId":Uuid::new_v4(), "profiles": profiles,
            "cards":[{"oracleId":Uuid::new_v4(), "definitionRevisionId":Uuid::new_v4(),
                      "program":evidence, "behaviorEvidence":evidence}],
        });
        let verify = |document: &serde_json::Value| {
            let bytes = serde_json::to_vec(document).unwrap();
            AdmissionManifest::verified(&bytes, digest(&bytes).as_str())
        };
        let manifest = verify(&document).unwrap();
        assert_eq!(manifest.profiles.len(), 7);
        assert!(
            manifest
                .single_match_profile("standard", PlayMode::Open, 0)
                .is_some()
        );
        assert!(
            manifest
                .single_match_profile("standard", PlayMode::Collection, 0)
                .is_none()
        );
        assert!(
            manifest
                .single_match_profile("standard", PlayMode::Open, 1)
                .is_none()
        );
        assert!(
            manifest
                .single_match_profile("draft", PlayMode::Open, 0)
                .is_some()
        );
        let mut bot = document.clone();
        bot["profiles"][0]["tablePolicy"] = json!({"mode":"collection","structure":"bo1","competitive":false,"controllers":["human","ai"],"aiSeats":1});
        let manifest = verify(&bot).unwrap();
        assert!(
            manifest
                .single_match_profile("standard", PlayMode::Collection, 1)
                .is_some()
        );
        assert!(
            manifest
                .single_match_profile("standard", PlayMode::Collection, 0)
                .is_none()
        );
        bot["profiles"][0]["tablePolicy"]["competitive"] = json!(true);
        assert!(
            verify(&bot)
                .unwrap()
                .single_match_profile("standard", PlayMode::Collection, 1)
                .is_none()
        );
        document["profiles"][5]["tablePolicy"]["competitive"] = json!(true);
        assert!(verify(&document).is_err());
        document["profiles"][5]["tablePolicy"]["competitive"] = json!(false);
        document["profiles"][0]["formatKey"] = json!("commander");
        assert!(verify(&document).is_err());
    }

    #[test]
    fn all_13_constructed_1v1_formats_including_duel_commander_verify_for_ranked() {
        let evidence = digest(b"all 1v1 ranked fixture");
        let formats = [
            "standard",
            "pioneer",
            "modern",
            "legacy",
            "vintage",
            "pauper",
            "premodern",
            "penny",
            "oldschool",
            "pre-fire-modern",
            "crucible",
            "canadian-highlander",
            "duel",
            "tlr",
        ];
        let profiles: Vec<_> = formats
            .into_iter()
            .map(|format| {
                json!({
                    "formatId": Uuid::new_v4(), "formatKey": format, "profileId": Uuid::new_v4(),
                    "profileRevision": format!("{format}-ranked-bo1-v1"),
                    "profileRules": "collection-ranked-1v1",
                    "profileEvidence": evidence, "minimumSeats": "2", "seatCapacity": "2",
                    "tablePolicy": {
                        "mode": "collection", "structure": "bo1", "competitive": true,
                        "controllers": ["human"]
                    },
                })
            })
            .collect();
        let mut document = json!({
            "schema": "spellwake-accepted-constructed-v2",
            "releaseId": Uuid::new_v4(),
            "legalityRevisionId": Uuid::new_v4(),
            "profiles": profiles,
            "cards": [{
                "oracleId": Uuid::new_v4(),
                "definitionRevisionId": Uuid::new_v4(),
                "program": evidence,
                "behaviorEvidence": evidence,
            }],
        });
        let verify = |doc: &serde_json::Value| {
            let bytes = serde_json::to_vec(doc).unwrap();
            AdmissionManifest::verified(&bytes, digest(&bytes).as_str())
        };
        assert_eq!(verify(&document).unwrap().profiles.len(), 14);
        // Open mode must never be marked competitive.
        document["profiles"][12]["tablePolicy"]["mode"] = json!("open");
        assert!(verify(&document).is_err());
        // Duel Commander must strictly be 2-seat 1v1.
        document["profiles"][12]["tablePolicy"]["mode"] = json!("collection");
        document["profiles"][12]["seatCapacity"] = json!("4");
        assert!(verify(&document).is_err());
    }

    #[test]
    fn manifest_binds_approved_bytes_and_unique_published_card_identity() {
        let hash = digest(b"retained behavior test");
        let card = json!({"oracleId":Uuid::new_v4(),"definitionRevisionId":Uuid::new_v4(),"program":hash,"behaviorEvidence":hash});
        let profile = json!({"formatId":Uuid::new_v4(),"formatKey":"legacy","profileId":Uuid::new_v4(),"profileRevision":"v1","profileRules":"ordinary-v1",
            "profileEvidence":hash,"minimumSeats":"2","seatCapacity":"3"});
        let original = json!({"schema":"spellwake-accepted-constructed-v1","releaseId":Uuid::new_v4(),"legalityRevisionId":Uuid::new_v4(),"profiles":[profile],"cards":[card]});
        let read = |value: &serde_json::Value| {
            let bytes = serde_json::to_vec(value).unwrap();
            AdmissionManifest::verified(&bytes, digest(&bytes).as_str())
        };
        assert!(read(&original).is_ok());
        let mut annotated = original.clone();
        for legal in [false, true] {
            annotated["cards"][0]["standardLegal"] = json!(legal);
            let manifest = read(&annotated).unwrap();
            assert_eq!(manifest.cards[0].standard_legal, Some(legal));
            assert_eq!(
                serde_json::to_value(&manifest.cards[0]).unwrap(),
                annotated["cards"][0]
            );
        }
        assert_eq!(
            serde_json::to_value(&read(&original).unwrap().cards[0]).unwrap(),
            card
        );
        let mut scoped = original.clone();
        scoped["schema"] = json!("spellwake-accepted-constructed-v2");
        assert!(read(&scoped).is_err());
        scoped["profiles"][0]["tablePolicy"] = json!({"mode":"collection","structure":"bo3","competitive":true,"controllers":["human"]});
        assert!(read(&scoped).is_ok());
        for kinds in [json!([]), json!(["human", "human"]), json!(["unknown"])] {
            let mut invalid = scoped.clone();
            invalid["profiles"][0]["tablePolicy"]["controllers"] = kinds;
            assert!(read(&invalid).is_err());
        }
        assert!(
            AdmissionManifest::verified(&serde_json::to_vec(&original).unwrap(), hash.as_str())
                .is_err()
        );
        for (field, value) in [
            ("cards", json!([])),
            ("cards", json!([card, card])),
            ("profiles", json!([profile, profile])),
            ("releaseId", json!(Uuid::nil())),
        ] {
            let mut changed = original.clone();
            changed[field] = value;
            assert!(read(&changed).is_err());
        }
        let mut altered = original.clone();
        altered["cards"][0]["program"] = json!("fixture");
        assert!(read(&altered).is_err());
    }
    #[test]
    fn accepts_and_indexes_catalogue_sized_manifests_with_their_original_pin() {
        let hash = digest(b"qualification fixture");
        const PREVIOUS_BYTE_LIMIT: usize = 2 * 1024 * 1024;
        let make_card = |index: u128| {
            json!({
                "oracleId": Uuid::from_u128(index),
                "definitionRevisionId": Uuid::from_u128(100_000 + index),
                "program": hash,
                "behaviorEvidence": hash,
            })
        };
        let row_bytes = serde_json::to_vec(&make_card(1)).unwrap().len();
        let count = (PREVIOUS_BYTE_LIMIT / row_bytes + 1) as u128;
        let cards: Vec<_> = (1..=count).rev().map(make_card).collect();
        let profiles: Vec<_> = ["standard", "pioneer", "modern", "legacy", "vintage"]
            .into_iter()
            .map(|key| json!({
                "formatId": Uuid::new_v4(), "formatKey": key,
                "profileId": Uuid::new_v4(), "profileRevision": "v1", "profileRules": "ordinary-v1",
                "profileEvidence": hash, "minimumSeats": "2", "seatCapacity": "2",
            }))
            .collect();
        let document = json!({
            "schema": "spellwake-accepted-constructed-v1",
            "releaseId": Uuid::new_v4(), "legalityRevisionId": Uuid::new_v4(),
            "profiles": profiles, "cards": cards,
        });
        let bytes = serde_json::to_vec(&document).unwrap();
        assert!(bytes.len() > PREVIOUS_BYTE_LIMIT);
        let pin = digest(&bytes);
        let manifest = AdmissionManifest::verified(&bytes, pin.as_str()).unwrap();
        assert_eq!(manifest.pin.as_ref(), Some(&pin));
        assert_eq!(manifest.cards.len() as u128, count);
        for index in [1, count / 2, count] {
            let found = manifest.approved_card(Uuid::from_u128(index)).unwrap();
            assert_eq!(
                found.definition_revision_id,
                Uuid::from_u128(100_000 + index)
            );
        }
        assert!(manifest.approved_card(Uuid::from_u128(count + 1)).is_none());
        assert!(
            AdmissionManifest::verified(&vec![b' '; MAX_MANIFEST_BYTES + 1], pin.as_str()).is_err()
        );
    }
}
