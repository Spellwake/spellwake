//! Private preparation observations, distinct from native qualification or Auth.
//! SQL owns canonical source hashes; no Rust JSON recanonicalization is attempted.
use crate::{
    ApiResponse,
    amount::Amount,
    backend::{BackendClient, BackendConfig, BackendError, RpcDiagnosticError},
    decks::{DeckSection, PlayMode},
    match_history::ControllerKind,
    provider_json::ObjectResponse,
    rooms::configuration::MatchStructure,
    source_protocol::{SourceProof, parse_utc_microsecond, valid_digest},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    error::Error,
    fmt,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use uuid::Uuid;

const FORMAT_SUMMARY_CACHE_TTL: Duration = Duration::from_secs(300);

type FormatSummaryCache = HashMap<(String, Uuid), (crate::account::FormatSummary, Instant)>;

fn format_summary_cache() -> &'static Mutex<FormatSummaryCache> {
    static CACHE: OnceLock<Mutex<FormatSummaryCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}
//222 bounds terms to2MiB. The status/sourceHash wrapper adds less than256bytes.
const MAX_PREPARATION_SOURCE_BYTES: u64 = 2 * 1024 * 1024 + 256;
mod between;
mod reserved;
pub use between::{
    NativeBetweenDecision, NativeBetweenMatch, NativeBetweenSource, NativeBetweenTerms,
};
pub use reserved::{NativeReservedGameMetadata, NativeReservedGameSource, NativeReservedSeat};

/// Safe redacted internal classification for preparation-source failures.
/// Never carries deck contents, tokens, seeds, or raw payload text.
enum PreparationFailureKind {
    Invalid(&'static str),
    Backend(BackendError),
    Rpc {
        rpc: &'static str,
        detail: RpcDiagnosticError,
    },
    UnexpectedFail {
        rpc: &'static str,
        fields: usize,
    },
}

/// Safe preparation-boundary failure with private transport/codec causes retained.
pub struct NativePreparationError(PreparationFailureKind);
impl fmt::Display for NativePreparationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("native preparation source is unavailable or inconsistent")
    }
}
impl fmt::Debug for NativePreparationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            PreparationFailureKind::Invalid(reason) => f
                .debug_struct("NativePreparationError")
                .field("kind", &"invalid")
                .field("reason", reason)
                .finish(),
            PreparationFailureKind::Backend(err) => f
                .debug_struct("NativePreparationError")
                .field("kind", &"backend")
                .field("error", err)
                .finish(),
            PreparationFailureKind::Rpc { rpc, detail } => f
                .debug_struct("NativePreparationError")
                .field("kind", &"rpc")
                .field("rpc", rpc)
                .field("tag", &detail.safe_tag())
                .finish(),
            PreparationFailureKind::UnexpectedFail { rpc, fields } => f
                .debug_struct("NativePreparationError")
                .field("kind", &"unexpected_fail")
                .field("rpc", rpc)
                .field("fields", fields)
                .finish(),
        }
    }
}
impl Error for NativePreparationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.0 {
            PreparationFailureKind::Backend(error) => Some(error as &(dyn Error + 'static)),
            _ => None,
        }
    }
}
fn invalid() -> NativePreparationError {
    NativePreparationError(PreparationFailureKind::Invalid("invariant"))
}
fn invalid_reason(reason: &'static str) -> NativePreparationError {
    NativePreparationError(PreparationFailureKind::Invalid(reason))
}
fn backend(error: BackendError) -> NativePreparationError {
    NativePreparationError(PreparationFailureKind::Backend(error))
}

/// Printing-specific facts come from the exact selected printing, never the
/// representative Oracle definition. Old admissions have no such record.
#[derive(serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PrintingRules {
    pub(crate) border_color: Option<String>,
    pub(crate) is_acorn: bool,
    pub(crate) watermarks: Vec<Option<String>>,
}
impl PrintingRules {
    fn valid(&self) -> bool {
        (1..=8).contains(&self.watermarks.len())
            && self
                .border_color
                .iter()
                .chain(self.watermarks.iter().flatten())
                .all(|label| {
                    !label.is_empty()
                        && label.len() <= 128
                        && label.trim() == label
                        && !label.chars().any(char::is_control)
                })
    }

    pub(super) fn physical(&self, finish: &str) -> spellwake_engine::program::PhysicalPrinting {
        use spellwake_engine::program::{BorderColor, PhysicalPrinting};
        PhysicalPrinting {
            border_color: match self.border_color.as_deref() {
                Some("silver") => Some(BorderColor::Silver),
                Some("black") => Some(BorderColor::Black),
                Some("white") => Some(BorderColor::White),
                Some("gold") => Some(BorderColor::Gold),
                Some("borderless") => Some(BorderColor::Borderless),
                _ => None,
            },
            is_acorn: self.is_acorn,
            is_foil: matches!(finish, "foil" | "etched"),
            watermarks: self.watermarks.clone(),
        }
    }
}
/// Exact printing identity copied with a sealed selected entry, not latest art.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationPrinting {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub id: Uuid,
    pub external_printing_ref: SourceProof,
    #[serde(default, deserialize_with = "crate::provider_json::optional_object")]
    pub(crate) rules: Option<PrintingRules>,
    pub finish: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub set_id: Uuid,
}
/// Shared222 selected-card projection, preserving nullable printing and quantity.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationEntry {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub entry_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub definition_id: Uuid,
    pub oracle_ref: SourceProof,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub definition_revision_id: Uuid,
    pub definition_revision_ref: SourceProof,
    pub rules_text_ref: SourceProof,
    pub program_ref: SourceProof,
    pub unlimited_basic_land: bool,
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub printing: Option<PreparationPrinting>,
    pub section: DeckSection,
    pub quantity: Amount,
}
/// Open Play custom card entry projected by `native_custom_deck_source` in `-v2` sources.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationCustomEntry {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub entry_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub custom_card_revision_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub custom_card_id: Uuid,
    pub rules_sha256: String,
    pub name: String,
    pub layout: String,
    pub rarity: String,
    pub faces_rules: Vec<spellwake_card_programs::custom_card::CustomCardFaceRules>,
    pub compiler_revision: String,
    pub section: DeckSection,
    pub quantity: Amount,
}

/// Profile revision captured by the SQL source, without executable readiness.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationProfile {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub id: Uuid,
    pub key: String,
    pub revision_ref: SourceProof,
    pub rules_ref: SourceProof,
    #[serde(deserialize_with = "Option::deserialize")]
    pub planar_pool_ref: Option<SourceProof>,
    pub minimum_seats: Amount,
    pub seat_capacity: Amount,
    pub qualification_ref: SourceProof,
}
impl PreparationProfile {
    fn valid(&self) -> bool {
        self.minimum_seats >= Amount::from(2u64)
            && self.minimum_seats <= self.seat_capacity
            && self.seat_capacity <= Amount::from(6u64)
    }
}
fn valid_controller(kind: ControllerKind, account: Option<Uuid>, sponsor: Option<Uuid>) -> bool {
    match kind {
        ControllerKind::Human => account.is_some() && sponsor.is_none(),
        ControllerKind::Ai => account.is_none() && sponsor.is_some(),
    }
}
fn roster_size(count: usize) -> Option<Amount> {
    u64::try_from(count).ok().map(Amount::from)
}
/// Original selected release source references; SQL labels do not certify bytes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationRelease {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub id: Uuid,
    pub release_ref: SourceProof,
    pub kernel_ref: SourceProof,
    pub rules_ref: SourceProof,
    pub program_manifest_ref: SourceProof,
    pub evidence_ref: SourceProof,
}
/// Room observation may precede another participant selecting a deck.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
#[serde(try_from = "String")]
pub enum PreparationStatus {
    Unselected,
    Unsupported,
    Available,
}
impl TryFrom<String> for PreparationStatus {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "unselected" => Ok(Self::Unselected),
            "unsupported" => Ok(Self::Unsupported),
            "available" => Ok(Self::Available),
            _ => Err("invalid preparation status"),
        }
    }
}
/// Occupied slot in canonical seat-index order. Sponsorship is not actor authority.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationSlot {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub slot_id: Uuid,
    pub seat_index: Amount,
    #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
    pub account_id: Option<Uuid>,
    #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
    pub sponsor_id: Option<Uuid>,
    pub controller_kind: ControllerKind,
    #[serde(deserialize_with = "Option::deserialize")]
    pub team_ref: Option<SourceProof>,
    pub ready: bool,
    pub source_status: PreparationStatus,
    #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
    pub selected_revision_id: Option<Uuid>,
    #[serde(deserialize_with = "crate::provider_json::optional_objects")]
    pub entries: Option<Vec<PreparationEntry>>,
    #[serde(default, deserialize_with = "crate::provider_json::optional_objects")]
    pub custom_entries: Option<Vec<PreparationCustomEntry>>,
}
/// Current room metadata at the exact requested revision.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreparationRoom {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub id: Uuid,
    pub revision: Amount,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub host_id: Uuid,
    pub state: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub configuration_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub profile_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub format_id: Uuid,
    pub mode: PlayMode,
    pub competitive: bool,
    pub structure: MatchStructure,
    #[serde(deserialize_with = "Option::deserialize")]
    pub countdown_at: Option<String>,
    #[serde(default)]
    pub allow_custom_cards: bool,
    #[serde(default)]
    pub share_host_decks: bool,
    #[serde(default)]
    pub planechase_enabled: bool,
    #[serde(default)]
    pub playing_for_ante: bool,
    #[serde(default)]
    pub range_of_influence: Option<u8>,
}
/// Exact222 source terms, shared later by preparation and original execution.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeRoomTerms {
    version: String,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub room: PreparationRoom,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub profile: PreparationProfile,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub release: PreparationRelease,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub legality_revision_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub slots: Vec<PreparationSlot>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoomRecord {
    source_hash: String,
    #[serde(deserialize_with = "crate::provider_json::object")]
    terms: NativeRoomTerms,
}

pub(super) fn valid_all_entries(
    entries: &[PreparationEntry],
    custom_entries: &[PreparationCustomEntry],
) -> bool {
    let mut total = Amount::from(0u64);
    let maximum = Amount::from(1000u64);
    let combined_len = entries.len().saturating_add(custom_entries.len());
    if combined_len == 0 || combined_len > 1000 {
        return false;
    }
    let mut ids = BTreeSet::new();
    for entry in entries {
        if !ids.insert(entry.entry_id)
            || entry.quantity.is_zero()
            || entry.quantity > maximum
            || entry
                .printing
                .as_ref()
                .and_then(|p| p.rules.as_ref())
                .is_some_and(|rules| !rules.valid())
        {
            return false;
        }
        let Ok(next) = total.checked_add(&entry.quantity) else {
            return false;
        };
        total = next;
    }
    for entry in custom_entries {
        if !ids.insert(entry.entry_id)
            || entry.custom_card_revision_id.is_nil()
            || entry.custom_card_id.is_nil()
            || entry.faces_rules.is_empty()
            || entry.faces_rules.len() > 2
            || entry.quantity.is_zero()
            || entry.quantity > maximum
        {
            return false;
        }
        let Ok(next) = total.checked_add(&entry.quantity) else {
            return false;
        };
        total = next;
    }
    total <= maximum
}
impl RoomRecord {
    fn valid(&self, room: Uuid, basis: &Amount, release: Uuid, legality: Uuid) -> bool {
        let t = &self.terms;
        let p = &t.profile;
        let allow_custom =
            t.room.allow_custom_cards && t.room.mode == PlayMode::Open && !t.room.competitive;
        valid_digest(&self.source_hash)
            && matches!(
                t.version.as_str(),
                "native-room-source-v1" | "native-room-source-v2"
            )
            && t.room.id == room
            && t.room.revision == *basis
            && t.release.id == release
            && t.legality_revision_id == legality
            && t.room.profile_id == p.id
            && p.valid()
            && matches!(t.room.state.as_str(), "lobby" | "countdown")
            && (t.room.mode != PlayMode::Open || !t.room.competitive)
            && (!(t.room.allow_custom_cards || t.room.share_host_decks)
                || (t.room.mode == PlayMode::Open && !t.room.competitive))
            && match (&t.room.countdown_at, t.room.state.as_str()) {
                (Some(time), "countdown") => parse_utc_microsecond(time).is_some(),
                (None, "lobby") => true,
                _ => false,
            }
            && !t.slots.is_empty()
            && t.slots.len() <= 6
            && roster_size(t.slots.len()).is_some_and(|count| count <= p.seat_capacity)
            && t.slots
                .iter()
                .map(|slot| slot.slot_id)
                .collect::<BTreeSet<_>>()
                .len()
                == t.slots.len()
            && t.slots
                .windows(2)
                .all(|pair| pair[0].seat_index < pair[1].seat_index)
            && t.slots.iter().all(|slot| {
                let custom = slot.custom_entries.as_deref().unwrap_or(&[]);
                slot.seat_index < p.seat_capacity
                    && valid_controller(slot.controller_kind, slot.account_id, slot.sponsor_id)
                    && (custom.is_empty() || allow_custom)
                    && match (
                        &slot.source_status,
                        &slot.selected_revision_id,
                        &slot.entries,
                    ) {
                        (PreparationStatus::Unselected, None, None)
                        | (PreparationStatus::Unsupported, Some(_), None) => custom.is_empty(),
                        (PreparationStatus::Available, Some(_), Some(entries)) => {
                            valid_all_entries(entries, custom)
                        }
                        _ => false,
                    }
            })
    }
}
/// Sealed consistent observation. It is neither a user capability nor a source lease.
pub struct NativeRoomSource {
    record: RoomRecord,
}
impl NativeRoomSource {
    /// Preserve the exact PostgreSQL canonical source hash for late SQL revalidation.
    pub fn source_hash(&self) -> &str {
        &self.record.source_hash
    }
    /// Borrow copied terms without changing their printing or source identity.
    pub fn terms(&self) -> &NativeRoomTerms {
        &self.record.terms
    }
}
/// Trusted preparation-source transport. Never configure this in distributed clients.
pub struct NativePreparationRepository {
    backend: BackendClient,
}
impl NativePreparationRepository {
    pub(crate) fn new(backend: BackendClient) -> Self {
        Self { backend }
    }
    fn record<T: DeserializeOwned>(
        &self,
        name: &'static str,
        payload: Value,
        unavailable_field: &'static str,
    ) -> Result<Option<T>, NativePreparationError> {
        let response: ObjectResponse<T> = self
            .backend
            .rpc_bounded_diagnostic(name, &payload, MAX_PREPARATION_SOURCE_BYTES)
            .map_err(|err| {
                NativePreparationError(PreparationFailureKind::Rpc {
                    rpc: name,
                    detail: err,
                })
            })?;
        match response.0 {
            ApiResponse::Success { data } => Ok(Some(data)),
            ApiResponse::Fail { data }
                if data.len() == 1
                    && data
                        .get(unavailable_field)
                        .is_some_and(|value| value == "unavailable") =>
            {
                Ok(None)
            }
            ApiResponse::Fail { data } => Err(NativePreparationError(
                PreparationFailureKind::UnexpectedFail {
                    rpc: name,
                    fields: data.len(),
                },
            )),
            ApiResponse::Error { .. } => Err(invalid_reason("api_error_response")),
        }
    }
    /// Read trusted server configuration.
    /// # Errors
    /// Rejects missing/invalid server origin, key or transport configuration.
    pub fn from_env() -> Result<Self, NativePreparationError> {
        let config = BackendConfig::from_env().map_err(backend)?;
        Ok(Self::new(
            BackendClient::new(
                config,
                "spellwake-native-preparation/1",
                Duration::from_secs(60),
            )
            .map_err(backend)?,
        ))
    }
    pub(super) fn constructed_format_summary(
        &self,
        format: Uuid,
    ) -> Result<crate::account::FormatSummary, NativePreparationError> {
        let cache_key = (self.backend.origin_str().to_owned(), format);
        let now = Instant::now();
        if let Ok(guard) = format_summary_cache().lock()
            && let Some((cached, fetched_at)) = guard.get(&cache_key)
            && now.saturating_duration_since(*fetched_at) < FORMAT_SUMMARY_CACHE_TTL
        {
            return Ok(cached.clone());
        }
        let bytes = self
            .backend
            .select_bytes_bounded(
                "format",
                &[
                    ("select", "id,key,name".to_owned()),
                    ("id", format!("eq.{format}")),
                ],
                4096,
            )
            .map_err(backend)?;
        let [row]: [crate::account::FormatSummary; 1] =
            serde_json::from_slice(&bytes).map_err(|_| invalid_reason("format_decode"))?;
        if row.id != format {
            return Err(invalid_reason("format_id_mismatch"));
        }
        if let Ok(mut guard) = format_summary_cache().lock() {
            if guard.len() >= 128 {
                guard.retain(|_, (_, ts)| {
                    now.saturating_duration_since(*ts) < FORMAT_SUMMARY_CACHE_TTL
                });
            }
            guard.insert(cache_key, (row.clone(), now));
        }
        Ok(row)
    }

    pub(super) fn constructed_format_key(
        &self,
        format: Uuid,
    ) -> Result<String, NativePreparationError> {
        Ok(self.constructed_format_summary(format)?.key)
    }

    /// Parse and validate an embedded room source returned alongside room provisioning,
    /// enforcing the exact same scope and slot invariants as `Self::room`.
    pub fn parse_room_source(
        raw: Value,
        room: Uuid,
        basis: &Amount,
        release: Uuid,
        legality: Uuid,
    ) -> Result<NativeRoomSource, NativePreparationError> {
        if [room, release, legality].iter().any(Uuid::is_nil) {
            return Err(invalid_reason("nil_room_scope"));
        }
        let record: RoomRecord =
            serde_json::from_value(raw).map_err(|_| invalid_reason("embedded_room_decode"))?;
        if record.valid(room, basis, release, legality) {
            Ok(NativeRoomSource { record })
        } else {
            Err(invalid_reason("room_record_invariant"))
        }
    }

    /// Read an exact room revision before native deck qualification.
    /// # Errors
    /// Rejects nil identifiers before IO, malformed/duplicate/non-object payloads,
    /// mismatched scope, invalid slot/entry relationships or unknown failures.
    /// Only the declared source-unavailable result becomes None.
    pub fn room(
        &self,
        room: Uuid,
        basis: &Amount,
        release: Uuid,
        legality: Uuid,
    ) -> Result<Option<NativeRoomSource>, NativePreparationError> {
        if [room, release, legality].iter().any(Uuid::is_nil) {
            return Err(invalid_reason("nil_room_scope"));
        }
        let record: Option<RoomRecord> = self.record(
            "read_native_room_source",
            json!({"p_room":room,"p_basis":basis,"p_release":release,"p_legality":legality}),
            "source",
        )?;
        record
            .map(|record| {
                if record.valid(room, basis, release, legality) {
                    Ok(NativeRoomSource { record })
                } else {
                    Err(invalid_reason("room_record_invariant"))
                }
            })
            .transpose()
    }
}

#[cfg(test)]
mod live;
#[cfg(test)]
pub(in crate::native_game) mod tests;
#[cfg(test)]
pub(crate) use tests::fixture as room_fixture;
