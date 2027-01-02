//! Signed admission for one explicitly published Commander release and profile.
use super::*;
use crate::{
    actor::ActorError,
    decks::PlayMode,
    match_history::ControllerKind,
    native_game::preparation_source::{NativeRoomSource, PreparationEntry, PreparationRelease},
    rooms::configuration::MatchStructure,
};
use num_traits::ToPrimitive;
use serde_json::{Value, json};
use spellwake_card_programs::commander::{CommanderError, prepare_deck};
use std::{collections::BTreeMap, path::Path};

mod refresh;

pub(in crate::native_game) const READY_PROOF: &str = "native-constructed-ready-v1/commander/";
pub(in crate::native_game) const COUNTDOWN_PROOF: &str =
    "native-constructed-ffa-candidate-v1/commander/";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CardApproval {
    definition_revision_id: Uuid,
    printing_id: Uuid,
    program: EvidenceHash,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CommanderRelease {
    schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vocabulary: Option<String>,
    pub(crate) release_id: Uuid,
    pub(crate) legality_revision_id: Uuid,
    pub(crate) format_id: Uuid,
    pub(crate) profile_id: Uuid,
    profile_qualification: EvidenceHash,
    cards: BTreeMap<Uuid, CardApproval>,
    #[serde(skip)]
    pin: Option<EvidenceHash>,
}

fn commander_deck_failure(error: CommanderError) -> Result<bool, EventStartError> {
    use CommanderError::*;
    match error {
        UnresolvedCatalogue | MissingSource(_) => {
            Err(EventStartError::Rejected("deck_source_mismatch"))
        }
        DeckSize
        | CommanderCount
        | UnknownCard(_)
        | IneligibleCard(_)
        | IneligibleCommander(_)
        | IncompatiblePartners
        | ChosenColor(_)
        | OffColor(_)
        | CopyLimit(_) => Ok(false),
    }
}

fn require_commander_deck(
    controller: ControllerKind,
    check: Result<bool, EventStartError>,
) -> Result<(), EventStartError> {
    if check? {
        return Ok(());
    }
    Err(EventStartError::Rejected(match controller {
        ControllerKind::Human => "human_deck_rejected",
        ControllerKind::Ai => "ai_deck_rejected",
    }))
}

impl CommanderRelease {
    pub(crate) fn from_env() -> Result<Option<Self>, ActorError> {
        let (Some(file), Some(pin)) = (
            std::env::var_os("SPELLWAKE_COMMANDER_RELEASE_MANIFEST"),
            std::env::var_os("SPELLWAKE_COMMANDER_RELEASE_MANIFEST_SHA256"),
        ) else {
            if std::env::var_os("SPELLWAKE_COMMANDER_RELEASE_MANIFEST").is_some()
                || std::env::var_os("SPELLWAKE_COMMANDER_RELEASE_MANIFEST_SHA256").is_some()
            {
                return Err(ActorError::Configuration);
            }
            return Ok(None);
        };
        let bytes = crate::catalogue_source::read_bounded(Path::new(&file), 16 * 1024 * 1024)
            .map_err(|_| ActorError::Configuration)?;
        Self::verified(&bytes, pin.to_str().ok_or(ActorError::Configuration)?).map(Some)
    }

    fn verified(bytes: &[u8], expected: &str) -> Result<Self, ActorError> {
        let pin = digest(bytes);
        if pin.as_str() != expected {
            return Err(ActorError::Configuration);
        }
        let mut release: Self =
            crate::decode_wire_object(bytes).map_err(|_| ActorError::Configuration)?;
        if release.schema != "spellwake-accepted-commander-v1"
            || [
                release.release_id,
                release.legality_revision_id,
                release.format_id,
                release.profile_id,
            ]
            .iter()
            .any(Uuid::is_nil)
            || !(1..=50_000).contains(&release.cards.len())
            || release.cards.iter().any(|(oracle, card)| {
                oracle.is_nil() || card.definition_revision_id.is_nil() || card.printing_id.is_nil()
            })
        {
            return Err(ActorError::Configuration);
        }
        release.pin = Some(pin);
        Ok(release)
    }

    pub(in crate::native_game) fn is_ranked_cedh_profile(
        profile: &crate::native_game::preparation_source::PreparationProfile,
    ) -> bool {
        profile.key == "commander_ffa"
            && profile.revision_ref.as_str() == "commander-ranked-bo1-v1"
            && profile.minimum_seats == crate::amount::Amount::from(4u64)
            && profile.seat_capacity == crate::amount::Amount::from(4u64)
    }

    pub(crate) fn two_headed_giant_profile_id() -> Uuid {
        Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2202)
    }

    pub(crate) const TEAMS: Uuid = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2206);
    pub(crate) const ALTERNATING: Uuid = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2207);
    pub(crate) const ARCHENEMY: Uuid = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2204);
    pub(crate) const EMPEROR: Uuid = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2203);
    pub(crate) const KINGDOMS: Uuid = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2205);
    pub(crate) const THREE_HEADED_GIANT: Uuid =
        Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2208);
    pub(crate) const FFA_SIX: Uuid = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2209);

    pub(crate) fn event_profile(&self, key: Option<&str>, seats: Option<u64>) -> Option<Uuid> {
        match (key, seats) {
            (Some("emperor"), Some(6)) => Some(Self::EMPEROR),
            (Some("kingdoms"), Some(5 | 6)) => Some(Self::KINGDOMS),
            (Some("archenemy"), Some(4)) => Some(Self::ARCHENEMY),
            (Some("teams"), Some(2..=6)) => Some(Self::TEAMS),
            (Some("alternating_teams"), Some(2..=6)) => Some(Self::ALTERNATING),
            (Some("two_headed_giant"), Some(4) | None) => Some(Self::two_headed_giant_profile_id()),
            (Some("three_headed_giant"), Some(6) | None) => Some(Self::THREE_HEADED_GIANT),
            (Some("free_for_all"), Some(5 | 6)) => Some(Self::FFA_SIX),
            (
                Some(
                    "emperor" | "kingdoms" | "archenemy" | "teams" | "alternating_teams"
                    | "two_headed_giant" | "three_headed_giant",
                ),
                _,
            ) => None,
            (Some("free_for_all"), Some(seats)) if !(2..=6).contains(&seats) => None,
            _ => Some(self.profile_id),
        }
    }

    pub(in crate::native_game) fn accepts_casual_profile(
        &self,
        profile: &crate::native_game::preparation_source::PreparationProfile,
    ) -> bool {
        if profile.id == self.profile_id {
            return true;
        }
        let minimum = match (
            profile.id,
            profile.key.as_str(),
            profile.revision_ref.as_str(),
        ) {
            (Self::ARCHENEMY, "archenemy", "commander-archenemy-v1") => {
                return profile.minimum_seats == crate::amount::Amount::from(4u64)
                    && profile.seat_capacity == crate::amount::Amount::from(4u64);
            }
            (Self::THREE_HEADED_GIANT, "three_headed_giant", "commander-3hg-v1") => 6u64,
            (Self::FFA_SIX, "free_for_all", "commander-ffa-6p-v1") => 2u64,
            (Self::TEAMS, "teams", "commander-teams-v1")
            | (Self::ALTERNATING, "alternating_teams", "commander-alternating-teams-v1") => 2u64,
            (Self::EMPEROR, "emperor", "commander-emperor-v1") => 6u64,
            (Self::KINGDOMS, "kingdoms", "commander-kingdoms-v1") => 5u64,
            _ => return Self::is_two_headed_giant_profile(profile),
        };
        profile.minimum_seats == crate::amount::Amount::from(minimum)
            && profile.seat_capacity == crate::amount::Amount::from(6u64)
    }

    pub(crate) fn is_two_headed_giant_profile(
        profile: &crate::native_game::preparation_source::PreparationProfile,
    ) -> bool {
        profile.id == Self::two_headed_giant_profile_id()
            && profile.key == "two_headed_giant"
            && profile.minimum_seats == crate::amount::Amount::from(4u64)
            && profile.seat_capacity == crate::amount::Amount::from(4u64)
    }

    pub(in crate::native_game) fn binds(
        &self,
        source: &NativeProgramSource,
        release: &PreparationRelease,
        format: Uuid,
        profile: &crate::native_game::preparation_source::PreparationProfile,
        legality: Uuid,
    ) -> bool {
        let profile_matches =
            self.accepts_casual_profile(profile) || Self::is_ranked_cedh_profile(profile);
        release.id == self.release_id
            && format == self.format_id
            && profile_matches
            && profile.qualification_ref.as_str() == self.profile_qualification.as_str()
            && profile.seat_capacity <= crate::amount::Amount::from(6)
            && legality == self.legality_revision_id
            && self
                .pin
                .as_ref()
                .is_some_and(|pin| release.evidence_ref.as_str() == pin.as_str())
            && release.kernel_ref.as_str() == format!("sha256:{}", native_runtime_identity())
            && release.rules_ref.as_str() == hash_text(source.vocabulary.rules_sha256()).as_str()
            && release.program_manifest_ref.as_str() == source.identity().as_str()
    }

    pub(in crate::native_game) fn validate_deck_with_custom(
        &self,
        source: &NativeProgramSource,
        entries: &[PreparationEntry],
        custom_entries: &[crate::native_game::preparation_source::PreparationCustomEntry],
        allow_custom_cards: bool,
    ) -> bool {
        self.check_event_deck(source, entries, custom_entries, allow_custom_cards)
            .unwrap_or(false)
    }

    fn check_event_deck(
        &self,
        source: &NativeProgramSource,
        entries: &[PreparationEntry],
        custom_entries: &[crate::native_game::preparation_source::PreparationCustomEntry],
        allow_custom_cards: bool,
    ) -> Result<bool, EventStartError> {
        let Some(inventory) = &source.commander_inventory else {
            return Err(EventStartError::Rejected("deck_source_mismatch"));
        };
        if !custom_entries.is_empty() && !allow_custom_cards {
            return Ok(false);
        }
        let mut main = Vec::new();
        let mut commanders = Vec::new();
        let mut count = 0;
        let mut companion = None;
        for entry in entries {
            if matches!(entry.section.as_str(), "considering" | "sideboard") {
                continue;
            }
            let oracle_raw = entry
                .oracle_ref
                .as_str()
                .strip_prefix("scryfall:oracle:")
                .unwrap_or(entry.oracle_ref.as_str());
            let Ok(oracle) = OracleId::try_from(oracle_raw.to_owned()) else {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            };
            if !Uuid::parse_str(oracle.as_str())
                .ok()
                .and_then(|id| self.cards.get(&id))
                .is_some_and(|card| {
                    card.definition_revision_id == entry.definition_revision_id
                        && entry.printing.is_some()
                        && card.program.as_str() == entry.program_ref.as_str()
                        && source.registry.resolve(&oracle).is_some()
                })
            {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            }
            let Some(quantity) = entry
                .quantity
                .integer()
                .to_usize()
                .filter(|n| (1..=100).contains(n))
            else {
                return Ok(false);
            };
            if entry.section.as_str() == "companion" {
                if quantity != 1 || companion.is_some() || !source.registry.resolve(&oracle).is_some_and(|p| {
                    let program = p.program();
                    program.continuous.as_deref().into_iter().chain(&program.additional_battlefield_abilities).any(|a| matches!(a, spellwake_engine::characteristics::StaticContinuousAbility::Companion { .. }))
                }) {
                    return Ok(false);
                }
                companion = Some(oracle);
                continue;
            }
            count += quantity;
            if count > 100 {
                return Ok(false);
            }
            match entry.section.as_str() {
                "main" => main.extend(std::iter::repeat_n(oracle, quantity)),
                "commander" if quantity == 1 => commanders.push(oracle),
                _ => return Ok(false),
            }
        }
        if custom_entries.is_empty() {
            match prepare_deck(
                inventory,
                &source.names,
                &commanders,
                &main,
                &BTreeMap::new(),
            ) {
                Ok(deck) => {
                    let Some(id) = companion.as_ref() else {
                        return Ok(true);
                    };
                    let colors = inventory
                        .source_color_identity(id.as_str())
                        .ok_or(EventStartError::Rejected("deck_source_mismatch"))?;
                    for color in colors {
                        use spellwake_engine::characteristics::Color;
                        let color = match color.as_str() {
                            "W" => Color::White,
                            "U" => Color::Blue,
                            "B" => Color::Black,
                            "R" => Color::Red,
                            "G" => Color::Green,
                            _ => return Err(EventStartError::Rejected("deck_source_mismatch")),
                        };
                        if !deck.color_identity().contains(&color) {
                            return Ok(false);
                        }
                    }
                    return Ok(!main.contains(id) && !commanders.contains(id));
                }
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        commanders_len = commanders.len(),
                        main_len = main.len(),
                        "validate_deck_with_custom prepare_deck rejected"
                    );
                    return commander_deck_failure(err);
                }
            }
        }
        let mut seen_names = std::collections::BTreeSet::<String>::new();
        let mut commander_ci = std::collections::BTreeSet::<String>::new();
        for cmd in &commanders {
            let Some(card) = source.source_card(cmd) else {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            };
            if !seen_names.insert(card.name.to_ascii_lowercase()) {
                return Ok(false);
            }
            let Some(ci) = inventory.source_color_identity(cmd.as_str()) else {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            };
            commander_ci.extend(ci.iter().cloned());
        }
        let mut official_main_ci = Vec::new();
        for oracle in main.iter().chain(companion.iter()) {
            let Some(card) = source.source_card(oracle) else {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            };
            let is_basic = card
                .faces
                .first()
                .and_then(|f| f.type_line.as_deref())
                .and_then(|line| line.split('—').next())
                .is_some_and(|left| left.split_whitespace().any(|w| w == "Basic"));
            if !is_basic && !seen_names.insert(card.name.to_ascii_lowercase()) {
                return Ok(false);
            }
            let Some(ci) = inventory.source_color_identity(oracle.as_str()) else {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            };
            official_main_ci.push(ci);
        }

        let mut custom_commanders = 0usize;
        let mut custom_main_ci = Vec::new();
        for ce in custom_entries {
            if ce.compiler_revision
                != spellwake_card_programs::catalog_support::SUPPORT_COMPILER_REVISION
            {
                return Err(EventStartError::Rejected("deck_source_mismatch"));
            }
            let compiled = spellwake_card_programs::custom_card::compile_custom_card(
                &spellwake_card_programs::custom_card::CustomCardCompileInput {
                    layout: ce.layout.clone(),
                    rarity: ce.rarity.clone(),
                    faces: ce.faces_rules.clone(),
                    set_plugin: None,
                },
                &source.vocabulary,
            );
            if compiled.report.rules_sha256 != ce.rules_sha256 {
                return Err(EventStartError::Rejected("rules_digest_mismatch"));
            }
            if !compiled.report.stage2_playable {
                return Ok(false);
            }
            let Some(quantity) = ce.quantity.integer().to_usize().filter(|n| *n == 1) else {
                return Ok(false);
            };
            if !seen_names.insert(ce.name.to_ascii_lowercase()) {
                return Ok(false);
            }
            count += quantity;
            if count > 100 {
                return Ok(false);
            }
            match ce.section.as_str() {
                "main" => custom_main_ci.push(compiled.report.color_identity),
                "commander" => {
                    let front = ce.faces_rules.first();
                    let eligible = front.is_some_and(|face| {
                        let types_part =
                            face.type_line.split('—').next().unwrap_or(&face.type_line);
                        let words: Vec<&str> = types_part.split_whitespace().collect();
                        (words.contains(&"Legendary") && words.contains(&"Creature"))
                            || face
                                .oracle_text
                                .to_ascii_lowercase()
                                .contains("can be your commander")
                    });
                    if !eligible {
                        return Ok(false);
                    }
                    commander_ci.extend(compiled.report.color_identity);
                    custom_commanders += 1;
                }
                _ => return Ok(false),
            }
        }
        let total_commanders = commanders.len() + custom_commanders;
        if count != 100 || !(1..=2).contains(&total_commanders) {
            return Ok(false);
        }
        if official_main_ci
            .iter()
            .any(|ci| ci.iter().any(|c| !commander_ci.contains(c)))
            || custom_main_ci
                .iter()
                .any(|ci| ci.iter().any(|c| !commander_ci.contains(c)))
        {
            return Ok(false);
        }
        Ok(true)
    }

    /// Prepare start inputs for a unified `single_match` event backed by a room.
    /// Does not require the host/caller to occupy a seated slot (supports `host_is_spectator`).
    pub(in crate::native_game) fn prepare_event_start(
        &self,
        source: &NativeProgramSource,
        observation: &NativeRoomSource,
    ) -> Result<(String, Value), EventStartError> {
        let terms = observation.terms();
        let room = &terms.room;
        let team_based =
            spellwake_engine::variants::TableVariant::from_profile_key(&terms.profile.key)
                .is_team_based();
        let distinct_teams: BTreeSet<&str> = terms
            .slots
            .iter()
            .filter_map(|slot| slot.team_ref.as_ref().map(|r| r.as_str()))
            .collect();
        if !self.binds(
            source,
            &terms.release,
            room.format_id,
            &terms.profile,
            terms.legality_revision_id,
        ) {
            tracing::warn!(
                release_id = %terms.release.id,
                expected_release_id = %self.release_id,
                profile_id = %terms.profile.id,
                expected_profile_id = %self.profile_id,
                legality_match = (terms.legality_revision_id == self.legality_revision_id),
                profile_qual_match = (terms.profile.qualification_ref.as_str() == self.profile_qualification.as_str()),
                evidence_match = self.pin.as_ref().is_some_and(|pin| terms.release.evidence_ref.as_str() == pin.as_str()),
                kernel_match = (terms.release.kernel_ref.as_str() == format!("sha256:{}", native_runtime_identity())),
                rules_match = (terms.release.rules_ref.as_str() == hash_text(source.vocabulary.rules_sha256()).as_str()),
                program_manifest_match = (terms.release.program_manifest_ref.as_str() == source.identity().as_str()),
                source_identity = %source.identity().as_str(),
                release_program_manifest = %terms.release.program_manifest_ref.as_str(),
                "prepare_event_start binds() failed"
            );
            return Err(EventStartError::Rejected("profile_or_release_mismatch"));
        }
        let is_ranked_cedh = room.mode == PlayMode::Collection && room.competitive;
        let mode_and_profile_ok = if is_ranked_cedh {
            Self::is_ranked_cedh_profile(&terms.profile)
                && !team_based
                && !room.allow_custom_cards
                && terms.slots.len() == 4
                && terms
                    .slots
                    .iter()
                    .all(|slot| slot.controller_kind == ControllerKind::Human)
                && terms
                    .slots
                    .iter()
                    .filter_map(|slot| slot.account_id)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == 4
        } else {
            !room.competitive
                && (room.mode == PlayMode::Open
                    || (room.mode == PlayMode::Collection && !room.allow_custom_cards))
                && self.accepts_casual_profile(&terms.profile)
                && terms.slots.len() >= 2
        };
        if !mode_and_profile_ok
            || !valid_event_lineup(
                &terms.profile.key,
                terms
                    .slots
                    .iter()
                    .map(|slot| slot.team_ref.as_ref().map(|team| team.as_str())),
            )
            || room.state != "countdown"
            || room.structure != MatchStructure::Bo1
            || (team_based && distinct_teams.len() < 2)
            || terms.slots.iter().any(|slot| {
                (!team_based && slot.team_ref.is_some())
                    || (team_based && slot.team_ref.is_none())
                    || !slot.ready
                    || (slot.controller_kind == ControllerKind::Ai
                        && slot.sponsor_id != Some(room.host_id))
            })
        {
            tracing::warn!(
                slots = terms.slots.len(),
                competitive = room.competitive,
                "prepare_event_start room/slot policy check failed"
            );
            return Err(EventStartError::Rejected("room_not_ready"));
        }
        let allow_custom =
            room.allow_custom_cards && room.mode == PlayMode::Open && !room.competitive;
        let mut inputs = Vec::with_capacity(terms.slots.len());
        for slot in &terms.slots {
            let revision_id = slot
                .selected_revision_id
                .ok_or(EventStartError::Rejected("missing_revision"))?;
            let Some(entries) = slot.entries.as_ref() else {
                tracing::warn!(slot_id = %slot.slot_id, %revision_id, "prepare_event_start slot has no entries");
                return Err(EventStartError::Rejected("missing_deck"));
            };
            require_commander_deck(
                slot.controller_kind,
                self.check_event_deck(
                    source,
                    entries,
                    slot.custom_entries.as_deref().unwrap_or(&[]),
                    allow_custom,
                ),
            )?;
            let snap_digest = digest(
                format!(
                    "spellwake-event-deck-snapshot-v1/{}/{}/{}",
                    observation.source_hash(),
                    slot.slot_id,
                    revision_id
                )
                .as_bytes(),
            );
            inputs.push(json!({
                "slotId": slot.slot_id,
                "revisionId": revision_id,
                "snapshotRef": snap_digest.as_str(),
            }));
        }
        let stamp = digest(observation.source_hash().as_bytes());
        let qualification_ref = format!("{COUNTDOWN_PROOF}{}", stamp.as_str());
        Ok((qualification_ref, Value::Array(inputs)))
    }

    pub(in crate::native_game) fn prepare_room(
        &self,
        source: &NativeProgramSource,
        observation: &NativeRoomSource,
        actor: Uuid,
        countdown: bool,
    ) -> Option<Value> {
        let terms = observation.terms();
        let room = &terms.room;
        let team_based =
            spellwake_engine::variants::TableVariant::from_profile_key(&terms.profile.key)
                .is_team_based();
        let distinct_teams: BTreeSet<&str> = terms
            .slots
            .iter()
            .filter_map(|slot| slot.team_ref.as_ref().map(|r| r.as_str()))
            .collect();
        let is_ranked_cedh = room.mode == PlayMode::Collection && room.competitive;
        let mode_and_profile_ok = if is_ranked_cedh {
            Self::is_ranked_cedh_profile(&terms.profile)
                && !team_based
                && !room.allow_custom_cards
                && terms.slots.len() == 4
                && terms
                    .slots
                    .iter()
                    .filter_map(|slot| slot.account_id)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == 4
        } else {
            !room.competitive
                && (room.mode == PlayMode::Open
                    || (room.mode == PlayMode::Collection && !room.allow_custom_cards))
                && self.accepts_casual_profile(&terms.profile)
        };
        if !self.binds(
            source,
            &terms.release,
            room.format_id,
            &terms.profile,
            terms.legality_revision_id,
        ) || !mode_and_profile_ok
            || room.structure != MatchStructure::Bo1
            || (team_based && distinct_teams.len() < 2)
            || terms.slots.iter().any(|slot| {
                (!team_based && slot.team_ref.is_some())
                    || (team_based && slot.team_ref.is_none())
                    || slot.controller_kind != ControllerKind::Human
            })
        {
            return None;
        }
        let actor_slot = terms
            .slots
            .iter()
            .find(|slot| slot.account_id == Some(actor))?;
        let selected = actor_slot.selected_revision_id?;
        let stamp = digest(observation.source_hash().as_bytes());
        let allow_custom =
            room.allow_custom_cards && room.mode == PlayMode::Open && !room.competitive;
        let qualified_roster = || {
            terms.slots.iter().all(|slot| {
                slot.entries.as_ref().is_some_and(|entries| {
                    self.validate_deck_with_custom(
                        source,
                        entries,
                        slot.custom_entries.as_deref().unwrap_or(&[]),
                        allow_custom,
                    )
                })
            })
        };
        let mut prepared = json!({
            "sourceHash":observation.source_hash(), "releaseId":self.release_id,
            "legalityRevisionId":self.legality_revision_id
        });
        if countdown {
            if !qualified_roster() {
                return None;
            }
            prepared["version"] = json!("native-countdown-prepared-v1");
            prepared["qualificationRef"] = json!(format!("{COUNTDOWN_PROOF}{}", stamp.as_str()));
            return Some(prepared);
        }
        prepared["selectedRevisionId"] = json!(selected);
        let entries = actor_slot.entries.as_ref()?;
        if !self.validate_deck_with_custom(
            source,
            entries,
            actor_slot.custom_entries.as_deref().unwrap_or(&[]),
            allow_custom,
        ) {
            prepared["version"] = json!("native-ready-rejected-v1");
            prepared["qualificationRef"] = json!("native-ready-deck-rejected-v1");
            return Some(prepared);
        }
        prepared["version"] = json!("native-ready-prepared-v1");
        prepared["qualificationRef"] = json!(format!("{READY_PROOF}{}", stamp.as_str()));
        if !actor_slot.ready
            && (room.state == "countdown"
                || terms
                    .slots
                    .iter()
                    .all(|slot| slot.ready || slot.slot_id == actor_slot.slot_id))
            && qualified_roster()
        {
            prepared["countdownQualificationRef"] =
                json!(format!("{COUNTDOWN_PROOF}{}", stamp.as_str()));
        }
        Some(prepared)
    }
}

// Reject an incomplete or unbalanced asymmetric table before reserving a match.
pub(super) fn valid_event_lineup<'a>(
    key: &str,
    teams: impl Iterator<Item = Option<&'a str>>,
) -> bool {
    match key {
        "teams" | "alternating_teams" => {
            let mut counts = BTreeMap::new();
            for team in teams {
                let Some(team @ ("team_a" | "team_b" | "team_c" | "team_d" | "team_e" | "team_f")) =
                    team
                else {
                    return false;
                };
                *counts.entry(team).or_insert(0usize) += 1;
            }
            counts.len() >= 2
                && counts.values().sum::<usize>() <= 6
                && (key == "teams" || counts.values().all(|v| Some(v) == counts.values().next()))
        }
        "two_headed_giant" => {
            let mut counts = BTreeMap::new();
            for team in teams {
                let Some(team) = team else { return false };
                *counts.entry(team).or_insert(0) += 1;
            }
            counts.len() == 2 && counts.values().all(|&count| count == 2)
        }
        "three_headed_giant" | "emperor" => {
            let mut counts = BTreeMap::new();
            for team in teams {
                let Some(team) = team else { return false };
                *counts.entry(team).or_insert(0) += 1;
            }
            counts.len() == 2 && counts.values().all(|&count| count == 3)
        }
        "archenemy" => {
            let mut counts = [0u8; 2];
            for team in teams {
                match team {
                    Some("archenemy") => counts[0] += 1,
                    Some("allies") => counts[1] += 1,
                    _ => return false,
                }
            }
            counts == [1, 3]
        }
        "kingdoms" => (5..=6).contains(&teams.count()),
        _ => true,
    }
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    #[test]
    fn commander_admission_source_errors_reach_http_as_unavailable() {
        use axum::http::StatusCode;
        let oracle = OracleId::try_from(Uuid::new_v4().to_string()).unwrap();
        let status = |error| {
            let failure =
                require_commander_deck(ControllerKind::Human, commander_deck_failure(error))
                    .unwrap_err();
            crate::api::event_admission_status(failure)
        };
        assert_eq!(
            status(CommanderError::UnresolvedCatalogue),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            status(CommanderError::MissingSource(oracle.clone())),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            status(CommanderError::IneligibleCard(oracle)),
            StatusCode::CONFLICT
        );
        assert_eq!(status(CommanderError::DeckSize), StatusCode::CONFLICT);
    }

    #[test]
    fn variant_admission_preserves_profile_and_requires_complete_sides() {
        let release = CommanderRelease {
            schema: String::new(),
            vocabulary: None,
            release_id: Uuid::nil(),
            legality_revision_id: Uuid::nil(),
            format_id: Uuid::nil(),
            profile_id: Uuid::nil(),
            profile_qualification: digest(b"test"),
            cards: BTreeMap::new(),
            pin: None,
        };
        for (key, count, expected) in [
            ("duel_1v1", 2, Some(release.profile_id)),
            ("archenemy", 3, None),
            ("archenemy", 4, Some(CommanderRelease::ARCHENEMY)),
            ("archenemy", 5, None),
            ("emperor", 6, Some(CommanderRelease::EMPEROR)),
            ("emperor", 5, None),
            ("kingdoms", 4, None),
            ("kingdoms", 5, Some(CommanderRelease::KINGDOMS)),
            ("kingdoms", 6, Some(CommanderRelease::KINGDOMS)),
            ("kingdoms", 7, None),
            (
                "two_headed_giant",
                4,
                Some(CommanderRelease::two_headed_giant_profile_id()),
            ),
            ("two_headed_giant", 6, None),
            (
                "three_headed_giant",
                6,
                Some(CommanderRelease::THREE_HEADED_GIANT),
            ),
            ("three_headed_giant", 4, None),
            ("free_for_all", 3, Some(release.profile_id)),
            ("free_for_all", 4, Some(release.profile_id)),
            ("free_for_all", 5, Some(CommanderRelease::FFA_SIX)),
            ("free_for_all", 6, Some(CommanderRelease::FFA_SIX)),
            ("teams", 3, Some(CommanderRelease::TEAMS)),
            ("teams", 6, Some(CommanderRelease::TEAMS)),
            ("alternating_teams", 4, Some(CommanderRelease::ALTERNATING)),
            ("alternating_teams", 6, Some(CommanderRelease::ALTERNATING)),
        ] {
            assert_eq!(
                release.event_profile(Some(key), Some(count)),
                expected,
                "{key} ({count} seats)"
            );
        }
        let a = Some("team_a");
        let b = Some("team_b");
        assert!(valid_event_lineup(
            "two_headed_giant",
            [a, b, a, b].into_iter()
        ));
        assert!(!valid_event_lineup(
            "two_headed_giant",
            [a, a, a, b].into_iter()
        ));
        assert!(valid_event_lineup(
            "three_headed_giant",
            [a, b, a, b, a, b].into_iter()
        ));
        assert!(!valid_event_lineup(
            "three_headed_giant",
            [a, a, a, a, b, b].into_iter()
        ));
        assert!(valid_event_lineup(
            "emperor",
            [a, b, a, b, a, b].into_iter()
        ));
        assert!(!valid_event_lineup(
            "emperor",
            [a, a, a, a, b, b].into_iter()
        ));
        assert!(!valid_event_lineup(
            "emperor",
            [a, None, a, b, a, b].into_iter()
        ));
        let c = Some("team_c");
        for key in ["teams", "alternating_teams"] {
            assert!(valid_event_lineup(key, [a, b, c, c, a, b].into_iter()));
            assert!(!valid_event_lineup(key, [a, a].into_iter()));
            assert!(!valid_event_lineup(key, [a, b, None].into_iter()));
            assert!(!valid_event_lineup(key, [a, b, Some("team_g")].into_iter()));
            assert_eq!(
                valid_event_lineup(key, [a, b, a].into_iter()),
                key == "teams"
            );
        }
        let arch = Some("archenemy");
        let ally = Some("allies");
        assert!(valid_event_lineup(
            "archenemy",
            [ally, ally, arch, ally].into_iter()
        ));
        for bad in [
            [ally; 4],
            [arch, arch, ally, ally],
            [arch, ally, None, ally],
            [arch, ally, a, ally],
        ] {
            assert!(!valid_event_lineup("archenemy", bad.into_iter()));
        }
        assert!(!valid_event_lineup("kingdoms", [None; 4].into_iter()));
        assert!(valid_event_lineup("kingdoms", [None; 5].into_iter()));
    }
}
