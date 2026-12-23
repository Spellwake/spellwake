//! Source-derived participant snapshots. This is not Auth, source admission,
//! historical replay authority, persistence or HTTP delivery.
use super::*;
use crate::{amount::Amount, player_wire::*, source_protocol::parse_utc_microsecond};
use serde::{Deserialize, Serialize};
use spellwake_contracts::creature_types::{CreatureTypeVocabulary, CreatureVocabularyId};
use spellwake_engine::{
    activated::ActivatedAbilityId,
    characteristics::{EvaluatedCharacteristics, ObjectCharacteristics, StaticAbilityId},
    effects::Program,
    mana::{ManaAbilityRef, ManaType},
    object_identity::{GameObject, ObjectId, ObjectZone},
    occurrence::{ExecutionBindings, WaitingInstance},
    priority::PriorityPhase,
    program::{ExecutableBody, TriggeredAbilityId},
    stack_window::{StackEntry, StackKind, WindowPhase},
    token::TokenEntryPreview,
};
use std::collections::BTreeSet;
fn activated_kind(
    ability: Option<&spellwake_engine::activated::ActivatedAbility>,
) -> PlayerAbilityKind {
    use spellwake_engine::{
        activated::{HandDiscardKeyword, PowerAbility, SourceCost},
        program::BodyTarget,
    };
    match ability.map(|a| (a.source_cost, &a.body.target)) {
        Some((
            SourceCost::Power {
                kind: PowerAbility::Crew,
                ..
            },
            _,
        )) => PlayerAbilityKind::Crew,
        Some((cost, _)) if cost.uses_contributors_origin() && cost.power_cost().is_none() => {
            PlayerAbilityKind::TapChosenPermanent
        }
        Some((
            SourceCost::Power {
                kind: PowerAbility::Station,
                ..
            },
            _,
        )) => PlayerAbilityKind::Station,
        Some((
            SourceCost::Power {
                kind: PowerAbility::Saddle,
                ..
            },
            _,
        )) => PlayerAbilityKind::Saddle,
        Some((SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling), _)) => {
            PlayerAbilityKind::Cycling
        }
        Some((SourceCost::Ninjutsu { .. }, _)) => PlayerAbilityKind::Ninjutsu,
        Some((SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute), _)) => {
            PlayerAbilityKind::Transmute
        }
        Some((_, BodyTarget::None)) => PlayerAbilityKind::ActivatedUntargeted,
        _ => PlayerAbilityKind::Activated,
    }
}
mod ability_text;
mod decisions;
mod values;
use values::*;

fn projected_player_counters<'a>(
    counters: impl IntoIterator<
        Item = (
            spellwake_engine::effects::CounterKind,
            &'a spellwake_contracts::RulesInteger,
        ),
    >,
) -> Result<Vec<PlayerCounter>, NativeProjectionError> {
    use spellwake_engine::effects::CounterKind;

    counters
        .into_iter()
        // Poison has its own field on the seat.
        .filter(|(kind, _)| *kind != CounterKind::Poison)
        .map(|(kind, amount)| {
            let label = kind.oracle_label();
            // A custom key can spell a built-in name. Wire names must be unique.
            let name = if matches!(kind, CounterKind::Custom(_))
                && CounterKind::from_oracle_label(&label)
                    .is_some_and(CounterKind::is_player_counter)
            {
                format!("Custom ({label})")
            } else {
                label.into_owned()
            };
            Ok(PlayerCounter {
                name,
                count: quantity(amount)?,
            })
        })
        .collect()
}

/// Trusted current-state disclosure, never a client-supplied authorization flag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NativeDisclosure {
    LiveParticipant,
    /// Requires an actual current native terminal outcome as well as the binding.
    /// Historical full-reveal archives require their separate host authority.
    CompletedParticipant,
}
/// Accepted host metadata. Scalar validity does not establish its provenance.
pub struct NativeProjectionMetadata {
    pub through_event_sequence: Amount,
    pub deadline_at: Option<String>,
    pub disclosure: NativeDisclosure,
}
/// Exact borrowed accepted cut authorized by independently verified completion.
/// Private fields and constructor prevent candidate bytes from becoming a permit.
pub(super) struct HistoricalProjectionPermit<'a> {
    source: &'a GameState,
    binding: NativeBinding,
    through: Amount,
}
impl<'a> HistoricalProjectionPermit<'a> {
    pub(super) fn from_cut(
        authority: &super::source_reader::HistoricalCompletionAuthority,
        cut: &super::source_reader::HistoricalCut<'a>,
    ) -> Result<Self, NativeProjectionError> {
        if !authority.permits(cut) {
            return Err(NativeProjectionError::NotCompleted);
        }
        let (source, binding, through) = cut.projection_source();
        Ok(Self {
            source,
            binding: binding.clone(),
            through: through.clone(),
        })
    }
    fn matches(&self, scope: &NativeScope<'_>, metadata: &NativeProjectionMetadata) -> bool {
        std::ptr::eq(self.source, scope.source)
            && self.binding.basis == scope.binding.basis
            && self.binding.public_basis == scope.binding.public_basis
            && self.binding.seats == scope.binding.seats
            && self.binding.viewer == scope.binding.viewer
            && self.binding.actor == scope.binding.actor
            && self.through == metadata.through_event_sequence
            && metadata.disclosure == NativeDisclosure::CompletedParticipant
    }
}
/// Actual projection and the independent metadata used to validate it.
///
/// Constructed only by native projection, never decoded from candidate bytes.
/// The native State stays borrowed by the scope; this owner retains only public
/// values and small source-derived membership/reference metadata. It grants no
/// participant authority or archive/source qualification by itself.
#[derive(Clone)]
pub struct NativeProjectedSnapshot {
    snapshot: PlayerSnapshot,
    roster: Vec<Uuid>,
    visible_objects: Vec<PlayerHandle>,
    known_identities: Vec<PlayerHandle>,
    ordered_zones: Vec<PlayerHandle>,
    ability_bindings: Vec<PlayerAbilityBinding>,
    full_disclosure: bool,
    vocabulary_id: CreatureVocabularyId,
    legal_surface: Option<legal_surface::LegalActionSurface>,
}
impl NativeProjectedSnapshot {
    /// Borrow the actual projected values without mutable access to their facts.
    pub fn snapshot(&self) -> &PlayerSnapshot {
        &self.snapshot
    }
    /// Authoritative full-zone legal priority action surface computed during live projection,
    /// if the viewer currently holds priority with no pending required decisions.
    pub fn legal_surface(&self) -> Option<&legal_surface::LegalActionSurface> {
        self.legal_surface.as_ref()
    }
    /// Discard validation metadata and move only the public snapshot.
    pub fn into_snapshot(self) -> PlayerSnapshot {
        self.snapshot
    }
    /// Borrow independently captured facts with the original typed vocabulary.
    /// The caller must obtain that vocabulary from the qualified original source;
    /// identity equality is consistency, not evidence of rules completeness.
    /// # Errors
    /// Rejects a different vocabulary instead of reinterpreting historical labels.
    pub fn facts<'a>(
        &'a self,
        vocabulary: &'a CreatureTypeVocabulary,
    ) -> Result<PlayerProjectionFacts<'a>, NativeProjectionError> {
        if vocabulary.id() != self.vocabulary_id {
            return Err(NativeProjectionError::InvalidMetadata);
        }
        Ok(PlayerProjectionFacts {
            basis: &self.snapshot.basis,
            viewer: self.snapshot.viewer_seat_id,
            roster: &self.roster,
            through_sequence: &self.snapshot.through_event_sequence,
            visible_objects: &self.visible_objects,
            known_identities: &self.known_identities,
            ordered_zones: &self.ordered_zones,
            authorized_full_disclosure: self.full_disclosure,
            creature_vocabulary: Some(vocabulary),
            ability_bindings: &self.ability_bindings,
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArchivedBinding {
    source: PlayerHandle,
    handle: PlayerHandle,
    kind: PlayerAbilityKind,
}
/// Retained private encoding of one SQL-winning projection and the independent
/// metadata captured when it was projected. Only the portable replay archive
/// stores it; a decoded value is restored, never relabelled as native output.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::native_game) struct ArchivedProjection {
    #[serde(deserialize_with = "crate::provider_json::object")]
    snapshot: PlayerSnapshot,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    roster: Vec<Uuid>,
    visible_objects: Vec<PlayerHandle>,
    known_identities: Vec<PlayerHandle>,
    ordered_zones: Vec<PlayerHandle>,
    ability_bindings: Vec<ArchivedBinding>,
    full_disclosure: bool,
    vocabulary_id: CreatureVocabularyId,
}
impl ArchivedProjection {
    /// Borrow the retained public values for comparison with the independent
    /// SQL-winning original View before restoring archive validation metadata.
    pub(in crate::native_game) fn snapshot(&self) -> &PlayerSnapshot {
        &self.snapshot
    }
}
/// Archived projection decoded from hash-verified published bytes. Callers must
/// still validate it against the archive's original vocabulary via facts().
pub(in crate::native_game) struct RestoredProjection {
    snapshot: PlayerSnapshot,
    roster: Vec<Uuid>,
    visible_objects: Vec<PlayerHandle>,
    known_identities: Vec<PlayerHandle>,
    ordered_zones: Vec<PlayerHandle>,
    ability_bindings: Vec<PlayerAbilityBinding>,
    full_disclosure: bool,
    vocabulary_id: CreatureVocabularyId,
}
impl NativeProjectedSnapshot {
    /// Copy the public values and validation metadata for private retention.
    pub(in crate::native_game) fn archive(&self) -> ArchivedProjection {
        ArchivedProjection {
            snapshot: self.snapshot.clone(),
            roster: self.roster.clone(),
            visible_objects: self.visible_objects.clone(),
            known_identities: self.known_identities.clone(),
            ordered_zones: self.ordered_zones.clone(),
            ability_bindings: self
                .ability_bindings
                .iter()
                .map(|binding| ArchivedBinding {
                    source: binding.source.clone(),
                    handle: binding.handle.clone(),
                    kind: binding.kind,
                })
                .collect(),
            full_disclosure: self.full_disclosure,
            vocabulary_id: self.vocabulary_id,
        }
    }
}
impl ArchivedProjection {
    pub(in crate::native_game) fn restore(self) -> RestoredProjection {
        RestoredProjection {
            snapshot: self.snapshot,
            roster: self.roster,
            visible_objects: self.visible_objects,
            known_identities: self.known_identities,
            ordered_zones: self.ordered_zones,
            ability_bindings: self
                .ability_bindings
                .into_iter()
                .map(|binding| PlayerAbilityBinding {
                    source: binding.source,
                    handle: binding.handle,
                    kind: binding.kind,
                })
                .collect(),
            full_disclosure: self.full_disclosure,
            vocabulary_id: self.vocabulary_id,
        }
    }
}
impl RestoredProjection {
    pub(in crate::native_game) fn snapshot(&self) -> &PlayerSnapshot {
        &self.snapshot
    }
    pub(in crate::native_game) fn full_disclosure(&self) -> bool {
        self.full_disclosure
    }
    /// # Errors
    /// Rejects a vocabulary other than the one recorded at projection time.
    pub(in crate::native_game) fn facts<'a>(
        &'a self,
        vocabulary: &'a CreatureTypeVocabulary,
    ) -> Result<PlayerProjectionFacts<'a>, NativeProjectionError> {
        if vocabulary.id() != self.vocabulary_id {
            return Err(NativeProjectionError::InvalidMetadata);
        }
        Ok(PlayerProjectionFacts {
            basis: &self.snapshot.basis,
            viewer: self.snapshot.viewer_seat_id,
            roster: &self.roster,
            through_sequence: &self.snapshot.through_event_sequence,
            visible_objects: &self.visible_objects,
            known_identities: &self.known_identities,
            ordered_zones: &self.ordered_zones,
            authorized_full_disclosure: self.full_disclosure,
            creature_vocabulary: Some(vocabulary),
            ability_bindings: &self.ability_bindings,
        })
    }
}
/// Immutable source description for a currently visible object.
/// No visibility, effective numeric truth or qualification is supplied here.
pub struct NativeObjectDisplay {
    pub definition_id: Option<Uuid>,
    pub printing_id: Option<Uuid>,
    pub custom_card_revision_id: Option<Uuid>,
    pub characteristics: PlayerCharacteristics,
}
/// Typed description role; not a serializable native ID or action permission.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NativeAbilityReference {
    Mana(ManaAbilityRef),
    Activated(ActivatedAbilityId),
    Triggered(TriggeredAbilityId),
    Continuous(StaticAbilityId),
}
/// Scope of immutable descriptions, separate from participant authorization.
/// A rules context alone cannot identify selected physical cards across games.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NativeDisplayScope {
    /// Descriptions shared by the rules source, without selected row identities.
    SourceOnly,
    /// Physical identities retained by one game's immutable Initial artifact.
    Game { game_id: Uuid, context_id: Uuid },
}
/// Required immutable source descriptions. Implementations must retain the
/// accepted source context; no latest-data, Debug or guessed-text fallback.
/// These methods may fail when the admitted source lacks a required description.
/// They never decide visibility, current arithmetic or native legality.
pub trait NativeDisplaySource {
    /// Exact immutable context used by this description source. Equality is a
    /// consistency check, not admission or independent provenance qualification.
    fn context(&self) -> &spellwake_engine::game::GameContext;
    /// Explicit physical-identity scope. This is consistency, not authorization.
    fn scope(&self) -> NativeDisplayScope;
    /// Describe only the actual visible physical origin and its copiable definition.
    /// # Errors
    /// Return a typed projection failure for missing or inconsistent source metadata.
    fn object(
        &self,
        object: &GameObject,
        definition: &Program,
    ) -> Result<NativeObjectDisplay, NativeProjectionError>;
    /// Describe one currently represented ability on a visible source.
    /// # Errors
    /// Reject missing or inconsistent source labels.
    fn ability(
        &self,
        object: &GameObject,
        current: &ObjectCharacteristics,
        ability: NativeAbilityReference,
    ) -> Result<String, NativeProjectionError>;
    /// Describe an actual public stack role, including copies/ability bindings.
    /// The body/bindings are privileged inputs, never serialized by the projector.
    /// # Errors
    /// Reject unavailable source descriptions rather than inventing a label.
    fn stack(
        &self,
        entry: &StackEntry,
        body: Option<&ExecutableBody>,
        bindings: Option<&ExecutionBindings>,
    ) -> Result<String, NativeProjectionError>;
    /// Describe an actual pending newcomer without inventing a physical ObjectId.
    /// # Errors
    /// Reject missing or inconsistent preview metadata.
    fn token_preview(&self, preview: &TokenEntryPreview) -> Result<String, NativeProjectionError>;
    /// Describe an actual pending trigger and its public captured appearance/body.
    /// # Errors
    /// Reject missing or inconsistent trigger metadata.
    fn trigger(&self, instance: &WaitingInstance) -> Result<String, NativeProjectionError>;
    /// Describe one exact eligible public damage-source occurrence, including LKI
    /// or spell-copy provenance without requiring a current physical incarnation.
    /// # Errors
    /// Reject missing or inconsistent immutable source descriptions.
    fn prevention_attempt(
        &self,
        attempt: &spellwake_engine::effects::DamageAllocationDomain,
    ) -> Result<String, NativeProjectionError>;
}
/// Safe projection failure; private causes remain inspectable through Error::source.
pub enum NativeProjectionError {
    Bridge(NativeBridgeError),
    Metadata(Box<dyn Error + Send + Sync>),
    MissingDisplay,
    InvalidMetadata,
    NotCompleted,
    MissingNativeValue,
    HiddenReference,
    InvalidSnapshot,
}
impl NativeProjectionError {
    /// Preserve an underlying source failure without exposing its message.
    pub fn metadata(error: impl Error + Send + Sync + 'static) -> Self {
        Self::Metadata(Box::new(error))
    }
}
impl fmt::Display for NativeProjectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bridge(_) => "native projection is unavailable",
            Self::Metadata(_) | Self::MissingDisplay => "native display source is unavailable",
            Self::InvalidMetadata => "native projection metadata is invalid",
            Self::NotCompleted => "native disclosure is unavailable",
            Self::MissingNativeValue => "native projection source is inconsistent",
            Self::HiddenReference => "native reference is not visible",
            Self::InvalidSnapshot => "native projection is invalid",
        })
    }
}
impl fmt::Debug for NativeProjectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl Error for NativeProjectionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Bridge(cause) => Some(cause),
            Self::Metadata(cause) => Some(cause.as_ref()),
            _ => None,
        }
    }
}
impl From<NativeBridgeError> for NativeProjectionError {
    fn from(value: NativeBridgeError) -> Self {
        Self::Bridge(value)
    }
}

/// Only the trusted spectator access record may grant hand visibility.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SpectatorHands {
    Hidden,
    Revealed,
}

impl NativeScope<'_> {
    /// One ephemeral, non-interactive projection. Never publish it as a seat receipt.
    pub(super) fn project_spectator(
        mut self,
        through: Amount,
        display: &dyn NativeDisplaySource,
        hands: SpectatorHands,
    ) -> Result<PlayerSnapshot, NativeProjectionError> {
        let metadata = NativeProjectionMetadata {
            through_event_sequence: through,
            deadline_at: None,
            disclosure: NativeDisclosure::LiveParticipant,
        };
        self.project_checked(&metadata, display, None, Some(hands), false)
            .map(NativeProjectedSnapshot::into_snapshot)
    }

    /// Build a participant snapshot and atomically retain its typed handle registry.
    /// The borrowed source is never changed. Only small binding/registry metadata
    /// is cloned for staging; explicit native CopyTargets probes own ephemeral candidates.
    /// # Errors
    /// Rejects invalid host metadata, live full disclosure, missing display/native
    /// values, unsupported public references and inconsistent/oversize snapshots.
    /// Every failure preserves the original source and issued registry.
    pub fn project(
        &mut self,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
    ) -> Result<PlayerSnapshot, NativeProjectionError> {
        self.project_with_facts(metadata, display)
            .map(NativeProjectedSnapshot::into_snapshot)
    }
    /// Project and retain the actual independent validation metadata.
    /// Uses the same atomic registry staging and disclosure checks as project().
    /// # Errors
    /// Returns the same source/display/visibility/projection errors as project().
    pub fn project_with_facts(
        &mut self,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
    ) -> Result<NativeProjectedSnapshot, NativeProjectionError> {
        self.project_checked(metadata, display, None, None, true)
    }
    /// Lightweight live participant snapshot projection that skips `populate_cast_offers`
    /// (legal-surface affordance probing). Used for read-only AI scheduler preview and
    /// compact-handle decoding when no published live view is cached yet.
    /// # Errors
    /// Returns the same source/display/visibility/projection errors as project().
    pub(crate) fn project_lightweight(
        &mut self,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
    ) -> Result<PlayerSnapshot, NativeProjectionError> {
        self.project_checked(metadata, display, None, None, false)
            .map(NativeProjectedSnapshot::into_snapshot)
    }
    pub(super) fn project_historical(
        &mut self,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
        permit: &HistoricalProjectionPermit<'_>,
    ) -> Result<NativeProjectedSnapshot, NativeProjectionError> {
        self.project_checked(metadata, display, Some(permit), None, true)
    }
    fn project_checked(
        &mut self,
        metadata: &NativeProjectionMetadata,
        display: &dyn NativeDisplaySource,
        permit: Option<&HistoricalProjectionPermit<'_>>,
        spectator: Option<SpectatorHands>,
        populate_offers: bool,
    ) -> Result<NativeProjectedSnapshot, NativeProjectionError> {
        if permit.is_some_and(|permit| !permit.matches(self, metadata)) {
            return Err(NativeProjectionError::InvalidMetadata);
        }
        if display.context() != &self.source.basis().context {
            return Err(NativeProjectionError::InvalidMetadata);
        }
        if let NativeDisplayScope::Game {
            game_id,
            context_id,
        } = display.scope()
            && (game_id != self.binding.public_basis.game_id
                || context_id != self.binding.public_basis.context_id)
        {
            return Err(NativeProjectionError::InvalidMetadata);
        }
        if metadata
            .deadline_at
            .as_ref()
            .is_some_and(|value| parse_utc_microsecond(value).is_none())
        {
            return Err(NativeProjectionError::InvalidMetadata);
        }
        if metadata.disclosure == NativeDisclosure::CompletedParticipant
            && self.source.outcome().is_none()
            && permit.is_none()
        {
            return Err(NativeProjectionError::NotCompleted);
        }
        let evaluated = self.evaluated_source()?.clone();
        let mut staged = self.staged_probe();
        let builder = Projection {
            scope: &mut staged,
            spectator,
            evaluated,
            metadata,
            display,
            objects: vec![],
            visible: BTreeSet::new(),
            known: vec![],
            ordered: vec![],
            abilities: vec![],
            stack: vec![],
        };
        let mut projected = builder.build()?;
        if spectator.is_none() && populate_offers {
            if metadata.disclosure == NativeDisclosure::LiveParticipant {
                populate_search_casts(&mut staged, display, &mut projected.snapshot)?;
            }
            populate_cast_offers(&staged, metadata, &mut projected)?;
        }
        staged.checked_probe()?;
        self.references = staged.references;
        self.used_handles = staged.used_handles;
        Ok(projected)
    }
}

fn populate_search_casts(
    scope: &mut NativeScope<'_>,
    display: &dyn NativeDisplaySource,
    snapshot: &mut PlayerSnapshot,
) -> Result<(), NativeProjectionError> {
    use spellwake_engine::game::RuleFrame;
    let Some(index) = snapshot
        .decisions
        .iter()
        .position(|d| matches!(d.domain, PlayerDomain::LibrarySearch { .. }))
    else {
        return Ok(());
    };
    let Some(RuleFrame::LibraryTop(frame)) = scope.source.pending_decision().map(|d| d.frame())
    else {
        return Ok(());
    };
    let engine = scope.source.execution();
    let mut offers = Vec::new();
    for &id in frame.domain_top_first() {
        let Some(program) = engine
            .copiable_program(id)
            .filter(|p| p.cast_while_searching_library)
        else {
            continue;
        };
        let source = scope.issue(NativeReference::Object(id))?;
        let card = engine
            .window()
            .cards()
            .get(id)
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        let label = display.object(card, program)?.characteristics.name;
        if let Some(offer) =
            legal_surface::search_cast_offer(scope, snapshot, source, program, label)
        {
            offers.push(offer);
        }
    }
    if let PlayerDomain::LibrarySearch { cast_offers, .. } = &mut snapshot.decisions[index].domain {
        *cast_offers = offers;
    }
    Ok(())
}

// These outputs describe choices for one atomic cast reply. No proposed
// activation is installed while the player is still deciding whether to cast.
fn populate_optional_cast_mana(scope: &NativeScope<'_>, snapshot: &mut PlayerSnapshot) {
    use legal_surface::{rules_int_to_u32, wire_mana_color};
    use spellwake_engine::effects::ManaActivationResult;
    let actor = scope.binding.actor;
    let game = scope.source.execution();
    let external_mana = game
        .evaluated_characteristics_shared()
        .map(|current| game.external_mana_tap_candidates(actor, &current))
        .unwrap_or_default();
    let spend = |color, amount: u32| {
        Some(ManaSpend {
            color: wire_mana_color(color),
            amount: RulesCount::try_from(amount.to_string()).ok()?,
        })
    };
    for object in &mut snapshot.visible_objects {
        if object.controller_seat_id.unwrap_or(object.owner_seat_id) != snapshot.viewer_seat_id
            && !scope
                .object(&object.handle)
                .is_ok_and(|id| external_mana.contains(&id))
        {
            continue;
        }
        for view in &mut object.abilities {
            if view.kind != PlayerAbilityKind::Mana {
                continue;
            }
            let Ok(NativeReference::ManaAbility { source, ability }) =
                scope.reference(&view.handle)
            else {
                continue;
            };
            let Ok(probe) = game.preview_cast_mana(actor, source, ability) else {
                continue;
            };
            match probe.result() {
                ManaActivationResult::Pending { frame } => {
                    for &kind in frame.colors() {
                        if let Some(output) = spend(kind, rules_int_to_u32(frame.amount())) {
                            view.cast_mana.push(PlayerCastManaOption {
                                chosen_color: Some(output.color),
                                produces: vec![output],
                            });
                        }
                    }
                }
                ManaActivationResult::Complete { .. } => {
                    let mut produces = Vec::new();
                    for kind in ManaType::ALL {
                        let before = rules_int_to_u32(&game.mana(actor, kind));
                        let after = rules_int_to_u32(&probe.state().mana(actor, kind));
                        if after > before
                            && let Some(output) = spend(kind, after - before)
                        {
                            produces.push(output);
                        }
                    }
                    if !produces.is_empty() {
                        view.cast_mana.push(PlayerCastManaOption {
                            chosen_color: None,
                            produces,
                        });
                    }
                }
                ManaActivationResult::PendingRule { .. } => {}
            }
        }
    }
}

#[inline(never)]
fn populate_cast_offers(
    scope: &NativeScope<'_>,
    metadata: &NativeProjectionMetadata,
    projected: &mut NativeProjectedSnapshot,
) -> Result<(), NativeProjectionError> {
    if metadata.disclosure == NativeDisclosure::LiveParticipant
        && !projected.snapshot.decisions.is_empty()
        && scope.source.pending_decision().is_some_and(|pending| {
            matches!(
                pending.frame(),
                spellwake_engine::game::RuleFrame::OptionalEffect(frame)
                    if frame.exile_cast().is_some()
            )
        })
    {
        populate_optional_cast_mana(scope, &mut projected.snapshot);
        return Ok(());
    }
    if metadata.disclosure == NativeDisclosure::LiveParticipant
        && legal_surface::is_mana_decision(&projected.snapshot)
    {
        let surface = legal_surface::probe_legal_surface(scope, &projected.snapshot)?;
        for object in &mut projected.snapshot.visible_objects {
            for ability in &mut object.abilities {
                if ability.kind == PlayerAbilityKind::Mana {
                    // Abilities with an explicit price use their action offer.
                    // Never expose the unpriced ActivateMana shortcut for them.
                    ability.can_activate = Some(surface.mana_sources.iter().any(|mana| {
                        mana.source == object.handle && mana.ability == ability.handle
                    }));
                }
            }
        }
        projected
            .snapshot
            .action_offers
            .clone_from(&surface.action_offers);
        // The AI controller reuses the same verified actions as the player view.
        projected.legal_surface = Some(surface);
        let facts = projected.facts(scope.source.execution().creature_vocabulary())?;
        return projected
            .snapshot
            .validate(&facts)
            .map_err(|_| NativeProjectionError::InvalidSnapshot);
    }
    // CR 805.6 shared-priority policy:
    // - `turn.priority_seat_ids` exposes `unpassed_priority_holders()` (seats that still owe a Pass).
    // - Cast/activation offers use `window().has_priority(actor)` (matching `legal_surface` and
    //   `cast_batch`), because any living teammate on the priority team may still cast/activate
    //   even after passing—doing so resets `current_team_passes` via `PriorityRound::record_action`.
    if metadata.disclosure != NativeDisclosure::LiveParticipant
        || scope.source.outcome().is_some()
        || !projected.snapshot.decisions.is_empty()
        || !scope
            .source
            .execution()
            .window()
            .has_priority(scope.binding.actor)
    {
        return Ok(());
    }
    let surface = legal_surface::probe_legal_surface(scope, &projected.snapshot)?;
    let activatable: BTreeSet<_> = surface
        .activatable_abilities
        .iter()
        .map(|(source, ability)| (source, ability))
        .collect();
    for object in &mut projected.snapshot.visible_objects {
        for ability in &mut object.abilities {
            let mana = surface
                .mana_sources
                .iter()
                .find(|source| source.source == object.handle && source.ability == ability.handle);
            // Choosing a color and other nonstandard actions need no fixed mana color
            // or standard payment offer to be legal.
            let offered =
                mana.is_some() || activatable.contains(&(&object.handle, &ability.handle));
            // Search for combinations of targets and cost objects is bounded.
            // A missed combination must not hide the manual picker.
            let partial = ability
                .input
                .as_ref()
                .is_some_and(|input| input.multiple_targets || input.selected_cost);
            ability.can_activate =
                (offered || !partial || surface.unfunded_activations.contains(&ability.handle))
                    .then_some(offered);
            if let Some(price) = surface.object_cost_offers.get(&ability.handle) {
                ability.object_cost_steps.clone_from(&price.steps);
                ability.object_cost_on_target = price.on_target;
                if let Some(input) = &mut ability.input {
                    input.selected_cost = true;
                }
            }
            ability.power_cost = surface
                .power_offers
                .iter()
                .find(|(handle, _)| *handle == ability.handle)
                .map(|(_, cost)| cost.clone());
            ability.activation = surface
                .activation_offers
                .iter()
                .find(|(handle, _)| *handle == ability.handle)
                .map(|(_, offer)| offer.clone());
            ability.mana_color = mana.and_then(|source| source.production.single_fixed_color());
        }
    }
    let mut seen_sources = BTreeSet::new();
    let mut offers = Vec::with_capacity(surface.castable_spells.len());
    for spell in &surface.castable_spells {
        if !seen_sources.insert(spell.source.clone()) {
            continue;
        }
        let mut seen_pay = BTreeSet::new();
        let pay_sources: Vec<PlayerHandle> = spell
            .pay_sources
            .iter()
            .filter(|handle| seen_pay.insert((*handle).clone()))
            .cloned()
            .collect();
        offers.push(crate::player_wire::PlayerCastOffer {
            has_more_prices: surface.price_queries.contains_key(&spell.source),
            target_query: spell.target_query,
            target_plans: spell.target_plans.clone(),
            x_resources: spell.x_resources.clone(),
            hybrid_choices: match spell.sample_action.as_ref() {
                Some(crate::player_wire::PlayerAction::CastWithResources {
                    hybrid_choices,
                    ..
                }) => hybrid_choices.clone(),
                _ => Vec::new(),
            },
            source: spell.source.clone(),
            taps: spell.taps.clone(),
            targets: if spell.untargeted || spell.modes.is_some() || spell.slots.is_some() {
                None
            } else {
                Some(spell.legal_targets.clone())
            },
            slots: spell.slots.clone(),
            use_slot_targets: spell.use_slot_targets,
            modes: spell.modes.clone(),
            choose: spell.choose,
            kicker_options: spell.kicker_options.clone(),
            x_choices: spell.x_choices.clone(),
            cost_options: spell.cost_options.clone(),
            resources: spell.resources.clone(),
            cost: spell.cost_text.clone(),
            pay_sources,
            payment: spell.payment.clone(),
        });
    }
    projected.snapshot.land_play_offers = Some(
        surface
            .land_plays
            .iter()
            .map(|play| play.source.clone())
            .collect(),
    );
    // Looking at a revealed library card does not need an engine command.
    // Only count cards already visible to this participant.
    let can_inspect_library = projected
        .snapshot
        .zones
        .iter()
        .any(|zone| zone.zone_type() == PlayerZoneKind::Library && !zone.objects().is_empty());
    projected.snapshot.has_priority_action =
        Some(surface.has_any_legal_non_pass || can_inspect_library);
    if let Some(pc) = &mut projected.snapshot.planechase {
        pc.can_roll = surface
            .special_actions
            .iter()
            .any(|a| matches!(a, crate::player_wire::PlayerAction::RollPlanarDie {}));
    }
    projected
        .snapshot
        .action_offers
        .clone_from(&surface.action_offers);
    projected.legal_surface = Some(surface);
    projected.snapshot.cast_offers = Some(offers);
    let facts = projected.facts(scope.source.execution().creature_vocabulary())?;
    projected
        .snapshot
        .validate(&facts)
        .map_err(|_| NativeProjectionError::InvalidSnapshot)
}
struct Projection<'a, 's> {
    spectator: Option<SpectatorHands>,
    scope: &'a mut NativeScope<'s>,
    evaluated: EvaluatedCharacteristics,
    metadata: &'a NativeProjectionMetadata,
    display: &'a dyn NativeDisplaySource,
    objects: Vec<PlayerObject>,
    visible: BTreeSet<ObjectId>,
    known: Vec<PlayerHandle>,
    ordered: Vec<PlayerHandle>,
    abilities: Vec<PlayerAbilityBinding>,
    stack: Vec<PlayerStackEntry>,
}
impl Projection<'_, '_> {
    fn issue(&mut self, reference: NativeReference) -> Result<PlayerHandle, NativeProjectionError> {
        Ok(self.scope.issue_evaluated(reference, &self.evaluated)?)
    }
    fn app_seat(&self, native: SeatId) -> Result<Uuid, NativeProjectionError> {
        self.scope
            .binding
            .seats
            .iter()
            .find(|entry| entry.native_seat == native)
            .map(|entry| entry.seat_id)
            .ok_or(NativeProjectionError::MissingNativeValue)
    }
    fn visible_object(&mut self, native: ObjectId) -> Result<PlayerHandle, NativeProjectionError> {
        if !self.visible.contains(&native) {
            return Err(NativeProjectionError::HiddenReference);
        }
        self.issue(NativeReference::Object(native))
    }
    fn target(
        &mut self,
        native: spellwake_engine::targets::TargetRef,
    ) -> Result<PlayerTarget, NativeProjectionError> {
        use spellwake_engine::targets::TargetRef;
        match native {
            TargetRef::Object(id) => Ok(PlayerTarget::Object {
                handle: self.visible_object(id)?,
            }),
            TargetRef::Stack(id) => Ok(PlayerTarget::Stack {
                handle: self.issue(NativeReference::Stack(id))?,
            }),
            TargetRef::Player(seat) => Ok(PlayerTarget::Seat {
                seat_id: self.app_seat(seat)?,
            }),
        }
    }
    fn build(mut self) -> Result<NativeProjectedSnapshot, NativeProjectionError> {
        let source = self.scope.source;
        let roster: Vec<_> = self
            .scope
            .binding
            .seats
            .iter()
            .map(|entry| entry.seat_id)
            .collect();
        let seats: Vec<_> = self
            .scope
            .binding
            .seats
            .iter()
            .map(|entry| entry.native_seat)
            .collect();
        let mut zones = vec![];
        for seat in &seats {
            for zone in [
                ObjectZone::Library(*seat),
                ObjectZone::Hand(*seat),
                ObjectZone::Graveyard(*seat),
            ] {
                zones.push(self.zone(zone)?);
            }
            if !source
                .execution()
                .window()
                .cards()
                .outside_the_game(*seat)
                .is_empty()
            {
                zones.push(self.zone(ObjectZone::OutsideTheGame(*seat))?);
            }
        }
        for zone in [
            ObjectZone::Battlefield,
            ObjectZone::Stack,
            ObjectZone::Exile,
            ObjectZone::Command,
        ] {
            zones.push(self.zone(zone)?);
        }
        for zone in [
            ObjectZone::Ante,
            ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever,
        ] {
            if source
                .execution()
                .window()
                .cards()
                .iter()
                .any(|card| card.zone() == zone)
            {
                zones.push(self.zone(zone)?);
            }
        }
        self.objects
            .sort_by(|left, right| left.handle.cmp(&right.handle));
        let mut players = vec![];
        for native in seats {
            let cards = source.execution().window().cards();
            let mut search_reveals: Vec<_> = source
                .search_reveals()
                .into_iter()
                .filter(|(card, _)| card.owner() == native)
                .map(|(card, program)| {
                    self.display
                        .object(card, program)
                        .map(|display| display.characteristics)
                })
                .collect::<Result<_, _>>()?;
            let search_reveal = search_reveals.first().cloned();
            if search_reveals.len() <= 1 {
                search_reveals.clear();
            }
            let cascade_reveals = source
                .cascade_reveals()
                .filter(|(object, _)| object.owner() == native)
                .map(|(object, face)| {
                    self.display
                        .object(object, face)
                        .map(|value| value.characteristics)
                })
                .collect::<Result<_, _>>()?;
            let face_down_reveals = source
                .face_down_reveals()
                .filter(|(object, _)| object.owner() == native)
                .map(|(object, face)| {
                    self.display
                        .object(object, face)
                        .map(|value| value.characteristics)
                })
                .collect::<Result<_, _>>()?;
            let phased_out = source
                .execution()
                .phased_permanents()
                .filter(|(object, _, _)| object.controller() == Some(native))
                .map(|(object, return_seat, program)| {
                    let face_down = object.face_down().is_some();
                    Ok(crate::player_wire::PlayerPhasedPermanent {
                        names: if face_down {
                            Vec::new()
                        } else {
                            program
                                .names
                                .iter()
                                .map(|name| name.as_str().to_owned())
                                .collect()
                        },
                        face_down,
                        tapped: object.tapped() == Some(true),
                        phase_in_seat_id: self.app_seat(return_seat)?,
                        loyalty: source
                            .execution()
                            .loyalty_counters()
                            .get(&object.id())
                            .map(quantity)
                            .transpose()?,
                    })
                })
                .collect::<Result<_, NativeProjectionError>>()?;
            let kingdoms_role = source.kingdoms().and_then(|state| {
                use crate::player_wire::PlayerKingdomsRole as Wire;
                use spellwake_engine::variants::KingdomsRole;
                let viewer = self.spectator.is_none().then_some(self.scope.binding.actor);
                state
                    .visible_role(native, viewer, source.conclusion().is_some())
                    .map(|role| match role {
                        KingdomsRole::King => Wire::King,
                        KingdomsRole::Knight => Wire::Knight,
                        KingdomsRole::Bandit => Wire::Bandit,
                        KingdomsRole::Assassin => Wire::Assassin,
                        KingdomsRole::Usurper => Wire::Usurper,
                    })
            });
            let mut other_commander_damage = Vec::new();
            let mut counted = BTreeSet::new();
            for card in cards
                .physical_objects()
                .filter(|card| card.owner() == native && !self.visible.contains(&card.id()))
            {
                let Some(id) = card.card_id() else { continue };
                let Some(record) = source.execution().commander_record(id) else {
                    continue;
                };
                if counted.insert(id) {
                    for (&recipient, amount) in record.combat_damage() {
                        other_commander_damage.push(PlayerCommanderDamage {
                            loss_threshold: source
                                .execution()
                                .commander_damage_threshold()
                                .map(quantity)
                                .transpose()?,
                            seat_id: self.app_seat(recipient)?,
                            amount: quantity(amount)?,
                        });
                    }
                }
            }
            // Do not transmit the order of any hidden zone.
            other_commander_damage
                .sort_by_key(|row| (row.seat_id, String::from(row.amount.clone())));
            players.push(PlayerSeatView {
                other_commander_damage,
                shared_team_life: matches!(
                    source.table_variant(),
                    spellwake_engine::variants::TableVariant::TwoHeadedGiant
                        | spellwake_engine::variants::TableVariant::ThreeHeadedGiant
                ),
                kingdoms_role,
                kingdoms_revealed: source.kingdoms().is_some_and(|state| {
                    state.is_revealed(native) || source.conclusion().is_some()
                }),
                phased_out,
                emblems: source.execution().emblems().filter(|emblem| emblem.controller == native).map(|emblem| match &emblem.definition {
                    spellwake_engine::emblem::EmblemDefinition::PreventAllButOne => PlayerEmblem::PreventAllButOne {},
                    spellwake_engine::emblem::EmblemDefinition::LoyaltyAnyTurn => PlayerEmblem::LoyaltyAnyTurn {},
                    spellwake_engine::emblem::EmblemDefinition::UnlimitedHandWithGraveyardReturn =>
                        PlayerEmblem::UnlimitedHandWithGraveyardReturn {},
                    spellwake_engine::emblem::EmblemDefinition::ReturnFallenArtifacts => PlayerEmblem::ReturnFallenArtifacts {},
                    spellwake_engine::emblem::EmblemDefinition::SacrificeCreatureGainLifeDraw => PlayerEmblem::SacrificeCreatureGainLifeDraw {},
                    spellwake_engine::emblem::EmblemDefinition::UpkeepDamage { amount } => PlayerEmblem::UpkeepDamage { amount: amount.clone() },
                    spellwake_engine::emblem::EmblemDefinition::SpellcastDamage { amount, noncreature_only } => PlayerEmblem::SpellcastDamage { amount: amount.clone(), noncreature_only: *noncreature_only },
                    spellwake_engine::emblem::EmblemDefinition::ControlledCreatureBonus { power_toughness, keywords } => PlayerEmblem::ControlledCreatureBonus {
                        power: power_toughness.power.clone(), toughness: power_toughness.toughness.clone(),
                        keywords: keywords.iter().copied().filter_map(keyword).collect(),
                    },
                    spellwake_engine::emblem::EmblemDefinition::Authored { label, .. } => {
                        let mut clean = String::new();
                        for ch in label.chars().filter(|ch| !ch.is_control()) {
                            if clean.len() + ch.len_utf8() > 512 {
                                break;
                            }
                            clean.push(ch);
                        }
                        PlayerEmblem::Authored {
                            label: if clean.is_empty() { "Emblem".to_owned() } else { clean },
                        }
                    }
                }).collect(),
                monarch: source.execution().monarch() == Some(native),
                city_blessing: source.execution().has_city_blessing(native),
                cascade_reveals,
                speed: source.execution().speed(native),
                face_down_reveals,
                search_reveal,
                search_reveals,
                seat_id: self.app_seat(native)?,
                team_id: source.execution().seat_teams().get(&native).map(|t| t.0),
                team_position: if source.table_variant().is_open_team_game()
                    || matches!(
                        source.table_variant(),
                        spellwake_engine::variants::TableVariant::TwoHeadedGiant
                            | spellwake_engine::variants::TableVariant::ThreeHeadedGiant
                    )
                {
                    source.execution().window().original_participants().iter().position(|&seat| seat==native).and_then(|index|u8::try_from(index).ok())
                } else {None},
                emperor_position: source.emperor().and_then(|state| {
                    state.play_order().iter().position(|&seat| seat == native)
                        .and_then(|index| u8::try_from(index).ok())
                }),
                life: source
                    .execution()
                    .life_total(native)
                    .ok_or(NativeProjectionError::MissingNativeValue)?
                    .clone(),
                poison: quantity(&source.execution().poison_counters(native))?,
                counters: projected_player_counters(source.execution().player_counters(native))?,
                mana_pool: ManaType::ALL
                    .into_iter()
                    .map(|kind| {
                        Ok(ManaSpend {
                            color: mana(kind),
                            amount: quantity(&source.execution().mana(native, kind))?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?,
                mana_lots: source.execution().floating_mana_lots().filter(|(_,lot)|lot.player == native).map(|(id,lot)| {
                    use spellwake_engine::mana::ManaSpendEffect;
                    use crate::player_wire::{PlayerManaLot, PlayerManaSpendEffect};
                    let effect = match lot.effect {
                        ManaSpendEffect::RetainUntilCleanup => PlayerManaSpendEffect::RetainUntilCleanup,
                        ManaSpendEffect::RetainUntilEndOfCombat => PlayerManaSpendEffect::RetainUntilEndOfCombat,
                        ManaSpendEffect::CommanderEntryCounters => PlayerManaSpendEffect::CommanderEntryCounters,
                        ManaSpendEffect::SharedCommanderTypeScry => PlayerManaSpendEffect::SharedCommanderTypeScry,
                        ManaSpendEffect::CommanderCastCountScry => PlayerManaSpendEffect::CommanderCastCountScry,
                        ManaSpendEffect::CantBeCountered(_) => PlayerManaSpendEffect::CantBeCountered,
                        ManaSpendEffect::GrantKeyword { .. } => PlayerManaSpendEffect::GrantKeyword,
                        ManaSpendEffect::GrantRiot(_) => PlayerManaSpendEffect::GrantRiot,
                        ManaSpendEffect::EntryPlusOneCounters { .. } => PlayerManaSpendEffect::EntryPlusOneCounters,
                        ManaSpendEffect::EntryPlusOneAndHexproofUntilNextTurn(_) => PlayerManaSpendEffect::EntryPlusOneAndHexproofUntilNextTurn,
                        ManaSpendEffect::CastDraw { .. } => PlayerManaSpendEffect::CastDraw,
                        ManaSpendEffect::CastGainLife { .. } => PlayerManaSpendEffect::CastGainLife,
                        ManaSpendEffect::CastScry { .. } => PlayerManaSpendEffect::CastScry,
                        ManaSpendEffect::CastCopySpell(_) => PlayerManaSpendEffect::CastCopySpell,
                        ManaSpendEffect::ExileOnResolveLinked { .. } => {
                            PlayerManaSpendEffect::ExileOnResolveLinked
                        }
                        ManaSpendEffect::CastCreateCreatureToken { .. } => {
                            PlayerManaSpendEffect::CastCopySpell
                        }
                    };
                    Ok(PlayerManaLot { id, effect, color: mana(lot.mana_type), amount: quantity(&lot.remaining)? })
                }).collect::<Result<_,NativeProjectionError>>()?,
                restricted_mana: source
                    .execution()
                    .restricted_mana()
                    .iter()
                    .filter(|((seat, _, _), amount)| *seat == native && amount.is_positive())
                    .map(|((_, kind, restriction), amount)| {
                        project_restricted_mana_spend(
                            *kind,
                            restriction,
                            amount,
                            source.execution().creature_vocabulary(),
                            |seat| self.app_seat(seat),
                        )
                    })
                    .collect::<Result<_, NativeProjectionError>>()?,
                hand_count: count(
                    cards
                        .iter()
                        .filter(|object| object.zone() == ObjectZone::Hand(native))
                        .count(),
                )?,
                library_count: count(cards.library(native).len())?,
                eliminated: !source.execution().window().participants().contains(&native)
                    || source.conclusion().is_some_and(|conclusion| {
                    conclusion.losing_players().any(|seat| seat == native)
                }),
            });
        }
        let turn = if let Some(turn) = source.turn() {
            let position = turn.position();
            // CR 805.6 shared-priority policy: expose unpassed priority holders so UIs and AI
            // know which teammates still owe a Pass (while `populate_cast_offers` and command
            // translation continue honoring `window().has_priority(actor)` for pass-resetting acts).
            let priority_seat_ids = match source.execution().window().phase() {
                WindowPhase::Priority(PriorityPhase::Ready { .. })
                    if source.outcome().is_none() && source.pending_decision().is_none() =>
                {
                    source
                        .execution()
                        .window()
                        .unpassed_priority_holders()
                        .into_iter()
                        .map(|seat| self.app_seat(seat))
                        .collect::<Result<Vec<_>, _>>()?
                }
                WindowPhase::Opening
                | WindowPhase::TurnWork
                | WindowPhase::Priority(_)
                | WindowPhase::Resolving(_)
                | WindowPhase::CheckingTargets(_)
                | WindowPhase::AllTargetsIllegal(_)
                | WindowPhase::StepEnded => vec![],
            };
            let active_seat_ids = source
                .execution()
                .active_team_seats()
                .into_iter()
                .map(|seat| self.app_seat(seat))
                .collect::<Result<Vec<_>, _>>()?;
            Some(PlayerTurn {
                number: RulesCount::try_from(position.number.to_string())
                    .map_err(|_| NativeProjectionError::InvalidSnapshot)?,
                day_night: match source.execution().day_night() {
                    spellwake_engine::day_night::DayNight::Neither => None,
                    spellwake_engine::day_night::DayNight::Day => Some(PlayerDayNight::Day),
                    spellwake_engine::day_night::DayNight::Night => Some(PlayerDayNight::Night),
                },
                active_seat_ids,
                priority_seat_ids,
                phase: phase(position.step.phase()),
                step: step(position.step),
            })
        } else {
            None
        };
        self.stack = self.stack_entries()?;
        let decisions = if self.spectator.is_some() {
            vec![]
        } else {
            self.decisions()?
        };
        let visible_objects: Vec<_> = self
            .objects
            .iter()
            .map(|object| object.handle.clone())
            .collect();
        let archenemy = if let Some(ae) = source.archenemy() {
            Some(crate::player_wire::PlayerArchenemy {
                seat_id: self.app_seat(ae.archenemy())?,
                deck_size: u32::try_from(ae.scheme_deck().len()).unwrap_or(u32::MAX),
                shared_life: ae.shared_life(),
                current: ae.last_set_in_motion().map(|card| card.name.clone()),
                ongoing: ae
                    .ongoing_schemes()
                    .iter()
                    .map(|card| card.name.clone())
                    .collect(),
                departed: ae.departed().iter().map(|card| card.name.clone()).collect(),
            })
        } else {
            None
        };
        let combat = source
            .execution()
            .combat()
            .map(
                |c| -> Result<Option<crate::player_wire::PlayerCombat>, NativeProjectionError> {
                    let mut attackers = Vec::new();
                    for entry in c.attackers() {
                        let obj = entry.combatant().object();
                        if !self.visible.contains(&obj) {
                            continue;
                        }
                        let attacker = self.scope.issue(NativeReference::Object(obj))?;
                        let target = if let Some(pw) = entry
                            .defending_planeswalker()
                            .filter(|id| self.visible.contains(id))
                        {
                            PlayerTarget::Object {
                                handle: self.scope.issue(NativeReference::Object(pw))?,
                            }
                        } else {
                            PlayerTarget::Seat {
                                seat_id: self.app_seat(entry.defender())?,
                            }
                        };
                        let defender = VisibleSubject::try_from(target)
                            .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                        attackers
                            .push(crate::player_wire::PlayerCombatAttacker { attacker, defender });
                    }
                    let mut blockers = Vec::new();
                    for entry in c.blockers() {
                        let obj = entry.combatant().object();
                        if !self.visible.contains(&obj) {
                            continue;
                        }
                        let blocked: Vec<PlayerHandle> = entry
                            .attackers()
                            .iter()
                            .filter(|id| self.visible.contains(id))
                            .map(|&id| self.scope.issue(NativeReference::Object(id)))
                            .collect::<Result<Vec<_>, _>>()?;
                        if blocked.is_empty() {
                            continue;
                        }
                        let blocker = self.scope.issue(NativeReference::Object(obj))?;
                        blockers.push(crate::player_wire::PlayerCombatBlocker {
                            blocker,
                            attackers: blocked,
                        });
                    }
                    if attackers.is_empty() && blockers.is_empty() {
                        Ok(None)
                    } else {
                        Ok(Some(crate::player_wire::PlayerCombat {
                            attackers,
                            blockers,
                        }))
                    }
                },
            )
            .transpose()?
            .flatten();
        let snapshot = PlayerSnapshot {
            archenemy,
            basis: self.scope.basis().clone(),
            viewer_seat_id: self.scope.viewer_seat_id(),
            players,
            turn,
            visible_objects: self.objects,
            zones,
            stack: self.stack,
            decisions,
            combat,
            cast_offers: None,
            action_offers: Vec::new(),
            land_play_offers: None,
            has_priority_action: None,
            planechase: source
                .planechase()
                .filter(|_| source.turn().is_some())
                .map(|pc| {
                    use spellwake_engine::variants::PlanarDieOutcome;
                    crate::player_wire::PlayerPlanechase {
                        rolls_this_turn: pc.rolls_this_turn(),
                        departed: pc
                            .departed_planes()
                            .iter()
                            .map(|p| p.name.clone())
                            .collect(),
                        next_roll_cost: pc.next_roll_generic_cost(),
                        last_roll: pc.last_roll().map(|outcome| {
                            match outcome {
                                PlanarDieOutcome::Blank => "blank",
                                PlanarDieOutcome::Chaos => "chaos",
                                PlanarDieOutcome::Planeswalk => "planeswalk",
                            }
                            .to_owned()
                        }),
                        can_roll: false,
                        deck_size: u32::try_from(pc.planar_deck().len()).unwrap_or(u32::MAX),
                    }
                }),
            through_event_sequence: self.metadata.through_event_sequence.clone(),
        };
        snapshot
            .validate(&PlayerProjectionFacts {
                basis: self.scope.basis(),
                viewer: self.scope.viewer_seat_id(),
                roster: &roster,
                through_sequence: &self.metadata.through_event_sequence,
                visible_objects: &visible_objects,
                known_identities: &self.known,
                ordered_zones: &self.ordered,
                authorized_full_disclosure: self.metadata.disclosure
                    == NativeDisclosure::CompletedParticipant,
                creature_vocabulary: Some(source.execution().creature_vocabulary()),
                ability_bindings: &self.abilities,
            })
            .map_err(|_| NativeProjectionError::InvalidSnapshot)?;
        Ok(NativeProjectedSnapshot {
            snapshot,
            roster,
            visible_objects,
            known_identities: self.known,
            ordered_zones: self.ordered,
            ability_bindings: self.abilities,
            full_disclosure: self.metadata.disclosure == NativeDisclosure::CompletedParticipant,
            vocabulary_id: source.execution().creature_vocabulary().id(),
            legal_surface: None,
        })
    }
    fn zone(&mut self, zone: ObjectZone) -> Result<PlayerZone, NativeProjectionError> {
        let source = self.scope.source;
        let (zone_type, owner) = match zone {
            ObjectZone::Library(seat) => (PlayerZoneKind::Library, Some(self.app_seat(seat)?)),
            ObjectZone::Hand(seat) => (PlayerZoneKind::Hand, Some(self.app_seat(seat)?)),
            ObjectZone::Graveyard(seat) => (PlayerZoneKind::Graveyard, Some(self.app_seat(seat)?)),
            ObjectZone::Battlefield => (PlayerZoneKind::Battlefield, None),
            ObjectZone::Stack => (PlayerZoneKind::Stack, None),
            ObjectZone::Exile => (PlayerZoneKind::Exile, None),
            ObjectZone::Command => (PlayerZoneKind::Command, None),
            ObjectZone::OutsideTheGame(seat) => {
                (PlayerZoneKind::OutsideTheGame, Some(self.app_seat(seat)?))
            }
            ObjectZone::Ante => (PlayerZoneKind::Ante, None),
            ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => {
                (PlayerZoneKind::AbsolutelyRemoved, None)
            }
        };
        let ids: Vec<_> = match zone {
            ObjectZone::Library(seat) => source.execution().window().cards().library(seat).to_vec(),
            ObjectZone::Graveyard(seat) => {
                source.execution().window().cards().graveyard(seat).to_vec()
            }
            _ => source
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|object| object.zone() == zone)
                .filter(|object| {
                    if zone == ObjectZone::Command
                        && source.archenemy().is_some_and(|ae| {
                            !ae.is_face_up(object.id())
                                && ae
                                    .scheme_deck()
                                    .iter()
                                    .any(|card| card.object_id == object.id())
                        })
                    {
                        return false;
                    }
                    zone != ObjectZone::Command
                        || !source.planechase().is_some_and(|pc| {
                            (source.turn().is_none() && pc.is_active_plane(object.id()))
                                || pc
                                    .planar_deck()
                                    .iter()
                                    .any(|card| card.object_id == object.id())
                        })
                })
                .map(GameObject::id)
                .collect(),
        };
        let handle = self.issue(NativeReference::Zone(zone))?;
        // A spectator has a camera seat, never its private knowledge. Do not
        // enter player-only library search, choice or reveal branches.
        if let Some(hands) = self.spectator
            && (matches!(zone, ObjectZone::Library(_))
                || matches!(zone, ObjectZone::Hand(_)) && hands == SpectatorHands::Hidden)
        {
            return Ok(PlayerZone::Hidden {
                handle,
                zone_type,
                owner_seat_id: owner,
                hidden_count: count(ids.len())?,
            });
        }
        let hidden = (self.spectator.is_some() && matches!(zone, ObjectZone::OutsideTheGame(_)))
            || self.spectator.is_none()
                && self.metadata.disclosure == NativeDisclosure::LiveParticipant
                && match zone {
                    ObjectZone::Library(_) => true,
                    ObjectZone::Hand(seat)
                        if source.table_variant().is_open_team_game()
                            || matches!(
                                source.table_variant(),
                                spellwake_engine::variants::TableVariant::TwoHeadedGiant
                                    | spellwake_engine::variants::TableVariant::ThreeHeadedGiant
                            ) =>
                    {
                        let actor = self.scope.binding.actor;
                        let circle = source.execution().window().participants();
                        seat != actor
                            && !(circle.contains(&actor)
                                && circle.contains(&seat)
                                && spellwake_engine::variants::are_teammates(
                                    source.seat_teams(),
                                    actor,
                                    seat,
                                )
                                && (matches!(
                                    source.table_variant(),
                                    spellwake_engine::variants::TableVariant::TeamVsTeam
                                        | spellwake_engine::variants::TableVariant::TwoHeadedGiant
                                        | spellwake_engine::variants::TableVariant::ThreeHeadedGiant
                                ) || spellwake_engine::variants::circular_seat_distance(
                                    circle, actor, seat,
                                ) == Some(1)))
                    }
                    ObjectZone::Hand(seat) | ObjectZone::OutsideTheGame(seat) => {
                        seat != self.scope.binding.actor
                    }
                    _ => false,
                };
        let total = ids.len();
        let ids = if hidden {
            match zone {
                ObjectZone::Library(owner) => {
                    let reveals = source.execution().draw_reveals(owner);
                    let top_visible = source
                        .execution()
                        .library_top_access(&self.evaluated, owner, self.scope.binding.actor)
                        .visible;
                    let order_domain: Vec<ObjectId> =
                        match source.pending_decision().map(|d| d.frame()) {
                            Some(spellwake_engine::game::RuleFrame::ResolutionGraveyardOrder(
                                frame,
                            )) if frame.chooser() == self.scope.binding.actor => {
                                frame.domain().to_vec()
                            }
                            Some(spellwake_engine::game::RuleFrame::RevealedPiles(frame))
                                if frame.chooser() == self.scope.binding.actor =>
                            {
                                match frame.choice() {
                                    spellwake_engine::effects::PileChoice::Take {
                                        first,
                                        second,
                                    } => first.iter().chain(second).copied().collect(),
                                    _ => Vec::new(),
                                }
                            }
                            Some(spellwake_engine::game::RuleFrame::PromptChoice(frame))
                                if frame.chooser() == self.scope.binding.actor =>
                            {
                                frame.visible_candidates(self.scope.binding.actor)
                            }
                            _ => Vec::new(),
                        };
                    ids.into_iter()
                        .enumerate()
                        .filter_map(|(i, id)| {
                            (reveals.contains(&id)
                                || (i == 0 && top_visible)
                                || order_domain.contains(&id))
                            .then_some(id)
                        })
                        .collect()
                }
                ObjectZone::Hand(_) => {
                    let revealed_select: Vec<ObjectId> =
                        match source.pending_decision().map(|d| d.frame()) {
                            Some(spellwake_engine::game::RuleFrame::ResolutionSelect(frame))
                                if frame.chooser() == self.scope.binding.actor =>
                            {
                                frame.domain().to_vec()
                            }
                            Some(spellwake_engine::game::RuleFrame::PromptChoice(frame))
                                if frame.chooser() == self.scope.binding.actor =>
                            {
                                frame.visible_candidates(self.scope.binding.actor)
                            }
                            _ => Vec::new(),
                        };
                    ids.into_iter()
                        .filter(|id| {
                            source.execution().revealed_by_ninjutsu(*id)
                                || revealed_select.contains(id)
                        })
                        .collect()
                }
                ObjectZone::OutsideTheGame(seat) => ids
                    .into_iter()
                    .filter(|&id| source.execution().revealed_companion(seat) == Some(id))
                    .collect(),
                _ => Vec::new(),
            }
        } else {
            ids
        };
        let concealed = total - ids.len();
        if hidden && ids.is_empty() {
            return Ok(PlayerZone::Hidden {
                handle,
                zone_type,
                owner_seat_id: owner,
                hidden_count: count(concealed)?,
            });
        }
        let order_known = matches!(zone, ObjectZone::Library(_) | ObjectZone::Graveyard(_));
        let mut objects = vec![];
        // Register every object visible in this zone before projecting any of
        // them so same-zone attachments (e.g. an earlier-ObjectId Equipment or
        // Aura attached to a later-ObjectId permanent) resolve cleanly instead
        // of failing with `NativeProjectionError::HiddenReference`.
        self.visible.extend(ids.iter().copied());
        for id in ids {
            let object = self.object(id, &handle)?;
            objects.push(object.handle.clone());
            if matches!(object.identity, PlayerObjectIdentity::Known { .. }) {
                self.known.push(object.handle.clone());
            }
            self.objects.push(object);
        }
        if order_known {
            self.ordered.push(handle.clone());
        } else {
            objects.sort();
        }
        if concealed > 0 {
            return Ok(PlayerZone::Mixed {
                handle,
                zone_type,
                owner_seat_id: owner,
                objects,
                hidden_count: count(concealed)?,
                order_known,
            });
        }
        Ok(PlayerZone::Visible {
            handle,
            zone_type,
            owner_seat_id: owner,
            objects,
            order_known,
        })
    }
    fn object(
        &mut self,
        id: ObjectId,
        zone: &PlayerHandle,
    ) -> Result<PlayerObject, NativeProjectionError> {
        let source = self.scope.source;
        let physical = source
            .execution()
            .window()
            .cards()
            .get(id)
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        let current = self
            .evaluated
            .get(id)
            .ok_or(NativeProjectionError::MissingNativeValue)?
            .clone();
        use spellwake_engine::face_down::FaceDownKind;
        let face_down = physical.face_down().map(|kind| match kind {
            FaceDownKind::Forest => PlayerFaceDownKind::Forest,
            FaceDownKind::Manifest => PlayerFaceDownKind::Manifest,
            FaceDownKind::Cloak => PlayerFaceDownKind::Cloak,
            FaceDownKind::Morph => PlayerFaceDownKind::Morph,
            FaceDownKind::Disguise => PlayerFaceDownKind::Disguise,
            FaceDownKind::HiddenAgenda | FaceDownKind::FaceDownCreature => {
                PlayerFaceDownKind::Morph
            }
        });
        let foretold = source.execution().foretold_on(id);
        let exiled_face_down_viewer = source.execution().face_down_exile_viewer(id);
        let may_look =
            (face_down.is_none() && foretold.is_none() && exiled_face_down_viewer.is_none())
                || self.spectator.is_none()
                    && (self.metadata.disclosure == NativeDisclosure::CompletedParticipant
                        || source.conclusion().is_some()
                        || (face_down.is_some()
                            && (current.controller == Some(self.scope.binding.actor)
                                || source
                                    .execution()
                                    .player_may_look_at_face_down(self.scope.binding.actor, id)))
                        || (foretold.is_some() && physical.owner() == self.scope.binding.actor)
                        || exiled_face_down_viewer == Some(self.scope.binding.actor));
        let face_down_order =
            if face_down.is_some() || foretold.is_some() || exiled_face_down_viewer.is_some() {
                let earlier = source
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|other| {
                        other.zone() == physical.zone()
                            && other.id() < id
                            && (other.face_down().is_some()
                                || source.execution().foretold_on(other.id()).is_some()
                                || source
                                    .execution()
                                    .face_down_exile_viewer(other.id())
                                    .is_some())
                    })
                    .count();
                Some(count(earlier + 1)?)
            } else {
                None
            };
        let mut face_up_options = Vec::new();
        if self.spectator.is_none()
            && face_down.is_some()
            && current.zone == ObjectZone::Battlefield
            && current.controller == Some(self.scope.binding.actor)
            && source.conclusion().is_none()
        {
            let preview = source
                .execution()
                .face_up_preview(id)
                .map_err(|_| NativeProjectionError::MissingNativeValue)?
                .ok_or(NativeProjectionError::MissingNativeValue)?;
            let mut options = preview
                .abilities
                .face_up
                .iter()
                .map(|&index| {
                    let rule = preview
                        .printed_text
                        .face_up_abilities
                        .get(index)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let price = source.execution().face_up_mana_cost(
                        &self.evaluated,
                        self.scope.binding.actor,
                        id,
                        rule,
                    );
                    Ok((index, price))
                })
                .collect::<Result<Vec<_>, NativeProjectionError>>()?;
            if let Some(price) = source.execution().manifest_face_up_cost(id) {
                options.push((preview.printed_text.face_up_abilities.len(), price.clone()));
            }
            for (index, price) in options {
                face_up_options.push(PlayerFaceUpOption {
                    x_count: match preview.printed_text.face_up_abilities.get(index) {
                        Some(spellwake_engine::face_down::FaceUpAbility::VariableX {
                            x_count,
                            ..
                        }) => Some((*x_count).max(1)),
                        _ => None,
                    },
                    ability: u16::try_from(index)
                        .map_err(|_| NativeProjectionError::InvalidSnapshot)?,
                    generic: quantity(&price.generic)?,
                    required: price
                        .required
                        .iter()
                        .map(|(kind, amount)| {
                            Ok(ManaSpend {
                                color: mana(*kind),
                                amount: quantity(amount)?,
                            })
                        })
                        .collect::<Result<_, NativeProjectionError>>()?,
                });
            }
        }
        let identity = if may_look {
            let definition =
                if face_down.is_some() || foretold.is_some() || exiled_face_down_viewer.is_some() {
                    source.execution().base_program(id)
                } else {
                    source.execution().display_program(id)
                }
                .ok_or(NativeProjectionError::MissingNativeValue)?;
            let display = self
                .display
                .object(physical, physical.displayed_face(definition))?;
            if display.definition_id.is_some_and(|id| id.is_nil())
                || display.printing_id.is_some_and(|id| id.is_nil())
                || display
                    .custom_card_revision_id
                    .is_some_and(|id| id.is_nil())
                || (display.definition_id.is_some() && display.custom_card_revision_id.is_some())
                || (self.display.scope() == NativeDisplayScope::SourceOnly
                    && (display.definition_id.is_some()
                        || display.printing_id.is_some()
                        || display.custom_card_revision_id.is_some()))
            {
                return Err(NativeProjectionError::InvalidMetadata);
            }
            PlayerObjectIdentity::Known {
                definition_id: display.definition_id,
                printing_id: display.printing_id,
                custom_card_revision_id: display.custom_card_revision_id,
                characteristics: Box::new(display.characteristics),
                current_names: if foretold.is_some() || exiled_face_down_viewer.is_some() {
                    spellwake_contracts::names::ObjectNames::nameless()
                } else {
                    current.current_names.clone()
                },
            }
        } else {
            PlayerObjectIdentity::Concealed {}
        };
        let handle = self.issue(NativeReference::Object(id))?;
        let mut abilities = vec![];
        let describe_activation = |label: String,
                                   definition: &spellwake_engine::activated::ActivatedAbility,
                                   terms: &spellwake_engine::characteristics::ActivationTerms|
         -> Result<_, NativeProjectionError> {
            let label = match terms.loyalty {
                _ if terms.variable_loyalty => format!("−X: {label}"),
                Some(n) if n > 0 => format!("+{n}: {label}"),
                Some(n) => format!("{n}: {label}"),
                None => label,
            };
            let power = if current.zone == ObjectZone::Battlefield
                && terms.restriction
                    == Some(spellwake_engine::activated::ActivationRestriction::PowerUp)
            {
                let price = source
                    .execution()
                    .power_up_mana_cost(id, &definition.mana_cost);
                Some(PlayerPowerUpCost {
                    generic: quantity(&price.generic)?,
                    required: price
                        .required
                        .iter()
                        .filter(|(_, n)| n.is_positive())
                        .map(|(color, amount)| {
                            Ok(ManaSpend {
                                color: mana(*color),
                                amount: quantity(amount)?,
                            })
                        })
                        .collect::<Result<_, NativeProjectionError>>()?,
                })
            } else {
                None
            };
            Ok((label, power))
        };
        for ability in current
            .mana_abilities()
            .into_iter()
            .map(NativeAbilityReference::Mana)
            .chain(
                current
                    .abilities
                    .activated
                    .iter()
                    .copied()
                    .map(NativeAbilityReference::Activated),
            )
            .chain(
                current
                    .abilities
                    .triggered
                    .iter()
                    .copied()
                    .map(NativeAbilityReference::Triggered),
            )
            .chain(
                current
                    .abilities
                    .continuous
                    .into_iter()
                    .chain(
                        current
                            .abilities
                            .additional_battlefield_abilities
                            .iter()
                            .copied(),
                    )
                    .map(NativeAbilityReference::Continuous),
            )
        {
            if foretold.is_some() || exiled_face_down_viewer.is_some() {
                break;
            }
            let (reference, kind) = match ability {
                NativeAbilityReference::Mana(ability) => (
                    NativeReference::ManaAbility {
                        source: id,
                        ability,
                    },
                    PlayerAbilityKind::Mana,
                ),
                NativeAbilityReference::Activated(ability) => (
                    NativeReference::ActivatedAbility {
                        source: id,
                        ability,
                    },
                    activated_kind(
                        current
                            .printed_text
                            .activated
                            .iter()
                            .find(|instance| instance.id == ability),
                    ),
                ),
                NativeAbilityReference::Triggered(ability) => (
                    NativeReference::TriggeredAbility {
                        source: id,
                        ability,
                    },
                    PlayerAbilityKind::Triggered,
                ),
                NativeAbilityReference::Continuous(ability) => (
                    NativeReference::ContinuousAbility {
                        source: id,
                        ability,
                    },
                    PlayerAbilityKind::Continuous,
                ),
            };
            let label = if matches!(
                ability,
                NativeAbilityReference::Activated(spellwake_engine::variants::DEPLOY_CREATURE)
            ) {
                "{T}: Deploy to teammate".into()
            } else if face_down.is_some() {
                match ability {
                    NativeAbilityReference::Triggered(_) => "Triggered ability",
                    NativeAbilityReference::Activated(_) => "Activated ability",
                    NativeAbilityReference::Continuous(_) => "Static ability",
                    NativeAbilityReference::Mana(_) => "Mana ability",
                }
                .into()
            } else {
                self.display.ability(physical, &current, ability)?
            };
            let issued = self.issue(reference)?;
            self.abilities.push(PlayerAbilityBinding {
                source: handle.clone(),
                handle: issued.clone(),
                kind,
            });
            let (label, power_up_cost) = match ability {
                NativeAbilityReference::Activated(number)
                    if let Some(definition) = current
                        .printed_text
                        .activated
                        .iter()
                        .find(|a| a.id == number) =>
                {
                    describe_activation(label, definition, &current.activation_terms(number, None))?
                }
                _ => (label, None),
            };
            let (oracle_text, input) =
                ability_text::printed(&current, ability, face_down.is_none());
            let class_level_unavailable = matches!(
                ability,
                NativeAbilityReference::Activated(number)
                    if current.zone == ObjectZone::Battlefield
                        && current.printed_text.activated.iter().any(|ab| {
                            ab.id == number
                                && matches!(
                                    ab.body.instructions.as_slice(),
                                    [spellwake_engine::program::Instruction::MutateObject(spec)]
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::ObjectMutation::StateMarker(
                                                spellwake_engine::toolbox::ObjectStateMarkerOp::AdvanceClassLevel(target)
                                            ) if target
                                                != self
                                                    .scope
                                                    .source
                                                    .execution()
                                                    .class_level(id)
                                                    .saturating_add(1)
                                        )
                                )
                        })
            );
            abilities.push(PlayerAbilityView {
                object_cost_on_target: false,
                object_cost_steps: Vec::new(),
                power_cost: None,
                oracle_text,
                input,
                can_activate: None,
                activation: None,
                mana_color: None,
                cast_mana: Vec::new(),
                power_up_cost,
                exhausted: class_level_unavailable
                    || matches!(ability,NativeAbilityReference::Activated(number) if self.scope.source.execution().ability_exhausted(id,number)),
                stable_key: Some(ability_stable_key(
                    self.scope.binding.public_basis.game_id,
                    self.scope.binding.viewer,
                    reference,
                )),
                handle: issued,
                kind,
                label,
            });
        }
        if foretold.is_none() && exiled_face_down_viewer.is_none() {
            for (effect, granted) in &current.granted_activated {
                let kind = activated_kind(Some(granted));
                let reference = NativeReference::GrantedAbility {
                    source: id,
                    effect: *effect,
                };
                let issued = self.issue(reference)?;
                self.abilities.push(PlayerAbilityBinding {
                    source: handle.clone(),
                    handle: issued.clone(),
                    kind,
                });
                let label = match granted.body.instructions.as_slice() {
                    [spellwake_engine::program::Instruction::StackOp(spec)]
                        if matches!(spec.op, spellwake_engine::toolbox::StackOpKind::Encore) =>
                    {
                        "Encore"
                    }
                    [spellwake_engine::program::Instruction::MutateObject(spec)]
                        if matches!(
                            spec.op,
                            spellwake_engine::toolbox::ObjectMutation::Regenerate
                        ) && (matches!(
                            spec.source,
                            spellwake_engine::toolbox::ObjectQuery::Source
                        ) || matches!(
                            &spec.source,
                            spellwake_engine::toolbox::ObjectQuery::EffectSubject(s)
                                if matches!(
                                    s.as_ref(),
                                    spellwake_engine::program::EffectSubject::AbilitySource
                                )
                        )) =>
                    {
                        "Regenerate this permanent"
                    }
                    [spellwake_engine::program::Instruction::MutateObject(spec)]
                        if matches!(
                            spec.op,
                            spellwake_engine::toolbox::ObjectMutation::Regenerate
                        ) && (matches!(
                            spec.source,
                            spellwake_engine::toolbox::ObjectQuery::Targets
                        ) || matches!(
                            &spec.source,
                            spellwake_engine::toolbox::ObjectQuery::EffectSubject(s)
                                if matches!(
                                    s.as_ref(),
                                    spellwake_engine::program::EffectSubject::TargetObject
                                )
                        )) =>
                    {
                        "Regenerate target permanent"
                    }
                    [spellwake_engine::program::Instruction::ZoneOp(spec)]
                        if matches!(
                            (&spec.source, &spec.destination),
                            (
                                spellwake_engine::toolbox::ObjectQuery::Targets,
                                spellwake_engine::toolbox::ZoneDest::Graveyard {
                                    semantics:
                                        spellwake_engine::toolbox::GraveyardSemantics::Destroy { .. },
                                },
                            )
                        ) =>
                    {
                        "Destroy target permanent"
                    }
                    _ => "Granted activated ability",
                };
                let terms = current.activation_terms(granted.id, Some(*effect));
                let (label, power_up_cost) = describe_activation(label.into(), granted, &terms)?;
                let exhausted = source
                    .execution()
                    .activation_exhausted(&current, granted.id, &terms);
                abilities.push(PlayerAbilityView {
                    object_cost_on_target: false,
                    object_cost_steps: Vec::new(),
                    power_cost: None,
                    oracle_text: terms
                        .oracle_text
                        .as_deref()
                        .filter(|_| face_down.is_none())
                        .map(str::to_owned),
                    input: Some(ability_text::activation(granted, &terms)),
                    can_activate: None,
                    activation: None,
                    mana_color: None,
                    cast_mana: Vec::new(),
                    power_up_cost,
                    exhausted,
                    stable_key: Some(ability_stable_key(
                        self.scope.binding.public_basis.game_id,
                        self.scope.binding.viewer,
                        reference,
                    )),
                    handle: issued,
                    kind,
                    label,
                });
            }
        }
        let mut counters = vec![];
        if let Some(values) = source.execution().power_toughness_counters(id) {
            for (name, value) in [("+1/+1", values.plus_one), ("-1/-1", values.minus_one)] {
                if value.is_positive() {
                    counters.push(PlayerCounter {
                        name: name.into(),
                        count: quantity(&value)?,
                    });
                }
            }
        }
        if let Some(n) = source.execution().lore_counters().get(&id) {
            counters.push(PlayerCounter {
                name: "lore".into(),
                count: quantity(n)?,
            });
        }
        if let Some(n) = source.execution().loyalty_counters().get(&id) {
            counters.push(PlayerCounter {
                name: "loyalty".into(),
                count: quantity(n)?,
            });
        }
        if let Some(n) = source.execution().charge_counters().get(&id) {
            counters.push(PlayerCounter {
                name: "charge".into(),
                count: quantity(n)?,
            });
        }
        for (name, kind) in [
            ("defense", spellwake_engine::effects::CounterKind::Defense),
            ("study", spellwake_engine::effects::CounterKind::Study),
            ("eyeball", spellwake_engine::effects::CounterKind::Eyeball),
            ("slime", spellwake_engine::effects::CounterKind::Slime),
            ("vow", spellwake_engine::effects::CounterKind::Vow),
            ("corpse", spellwake_engine::effects::CounterKind::Corpse),
            ("blessing", spellwake_engine::effects::CounterKind::Blessing),
            ("despair", spellwake_engine::effects::CounterKind::Despair),
            (
                "hatchling",
                spellwake_engine::effects::CounterKind::Hatchling,
            ),
            (
                "indestructible",
                spellwake_engine::effects::CounterKind::Indestructible,
            ),
            ("page", spellwake_engine::effects::CounterKind::Page),
            ("quest", spellwake_engine::effects::CounterKind::Quest),
            ("verse", spellwake_engine::effects::CounterKind::Verse),
        ] {
            let count = source.execution().counters_of_kind(id, kind);
            if count.is_positive() {
                counters.push(PlayerCounter {
                    name: name.into(),
                    count: quantity(&count)?,
                });
            }
        }
        for (name, counts) in [
            ("suspect", source.execution().suspect_counters()),
            ("storage", source.execution().storage_counters()),
            ("fade", source.execution().fade_counters()),
            ("time", source.execution().time_counters()),
        ] {
            if let Some(amount) = counts.get(&id) {
                counters.push(PlayerCounter {
                    name: name.into(),
                    count: quantity(amount)?,
                });
            }
        }
        if let Some(amount) = source.execution().age_counters().get(&id) {
            counters.push(PlayerCounter {
                name: "age".into(),
                count: quantity(amount)?,
            });
        }
        for (kind, amount) in source.execution().extra_named_counters(id) {
            if matches!(
                kind,
                spellwake_engine::effects::CounterKind::Study
                    | spellwake_engine::effects::CounterKind::Eyeball
                    | spellwake_engine::effects::CounterKind::Slime
            ) {
                continue;
            }
            counters.push(PlayerCounter {
                name: kind.oracle_label().into_owned(),
                count: quantity(&amount)?,
            });
        }
        let abilities_removed =
            current.abilities.cast_abilities_removed || current.abilities.layer6_all_removed;
        let projected_keywords: Vec<PlayerKeyword> = {
            let mut seen = std::collections::BTreeSet::new();
            current
                .keywords
                .iter()
                .copied()
                .filter_map(keyword)
                .chain(
                    current
                        .printed_text
                        .activation_tables
                        .restrictions
                        .iter()
                        .any(|(id, r)| {
                            *r == spellwake_engine::activated::ActivationRestriction::PowerUp
                                && current.abilities.activated.contains(id)
                        })
                        .then_some(PlayerKeyword::PowerUp),
                )
                .chain(
                    current
                        .toxic_value
                        .is_some()
                        .then_some(PlayerKeyword::Toxic),
                )
                .chain(
                    current
                        .printed_text
                        .triggered
                        .iter()
                        .filter(|a| current.abilities.triggered.contains(&a.id))
                        .filter_map(|a| {
                            match &a.condition.event {
                            spellwake_engine::program::TriggerEvent::Attacks {
                                subject,
                                mode:
                                    spellwake_engine::program::AttackTriggerMode::Individual {
                                        capture_defender: true,
                                    },
                            } if *subject
                                == spellwake_engine::program::ObjectFilter::self_object() =>
                            {
                                if a.body.instructions.iter().any(|op| {
                                    matches!(
                                        op,
                                        spellwake_engine::program::Instruction::MutateObject(spec)
                                            if matches!(
                                                spec.op,
                                                spellwake_engine::toolbox::ObjectMutation::Myriad
                                            )
                                    )
                                }) {
                                    Some(PlayerKeyword::Myriad)
                                } else if a.body.instructions.iter().any(|op| {
                                    matches!(
                                        op,
                                        spellwake_engine::program::Instruction::ZoneOp(spec)
                                            if spec.as_group_sacrifice().is_some()
                                    )
                                }) {
                                    Some(PlayerKeyword::Annihilator)
                                } else {
                                    None
                                }
                            }
                            spellwake_engine::program::TriggerEvent::Keyword(
                                spellwake_engine::program::TriggerKeywordEvent::Counter(k),
                            ) => match k {
                                spellwake_engine::program::CounterKeyword::Fading(_) => {
                                    Some(PlayerKeyword::Fading)
                                }
                                spellwake_engine::program::CounterKeyword::Vanishing(_) => {
                                    Some(PlayerKeyword::Vanishing)
                                }
                                spellwake_engine::program::CounterKeyword::Persist => {
                                    Some(PlayerKeyword::Persist)
                                }
                                spellwake_engine::program::CounterKeyword::Undying => {
                                    Some(PlayerKeyword::Undying)
                                }
                                _ => None,
                            },
                            spellwake_engine::program::TriggerEvent::Keyword(
                                spellwake_engine::program::TriggerKeywordEvent::Upkeep(
                                    spellwake_engine::program::UpkeepKeyword::Echo,
                                ),
                            ) => Some(PlayerKeyword::Echo),
                            spellwake_engine::program::TriggerEvent::Keyword(
                                spellwake_engine::program::TriggerKeywordEvent::Upkeep(
                                    spellwake_engine::program::UpkeepKeyword::CumulativeUpkeep,
                                ),
                            ) => Some(PlayerKeyword::CumulativeUpkeep),
                            _ => match a.body.instructions.as_slice() {
                                [
                                    _,
                                    spellwake_engine::program::Instruction::MutatePlayer(spec),
                                ] if matches!(
                                    spec.op,
                                    spellwake_engine::toolbox::PlayerMutation::KeywordAction(
                                        spellwake_engine::toolbox::PlayerKeywordAction::ExtortDrain
                                    )
                                ) =>
                                {
                                    Some(PlayerKeyword::Extort)
                                }
                                [
                                    _,
                                    spellwake_engine::program::Instruction::MutateObject(spec),
                                ] => match &spec.op {
                                    spellwake_engine::toolbox::ObjectMutation::ResolveTransfer(
                                        key,
                                    ) => {
                                        use spellwake_engine::program::TransferKeyword;
                                        Some(match key {
                                            TransferKeyword::Graft(_) => PlayerKeyword::Graft,
                                            TransferKeyword::Modular(_) => PlayerKeyword::Modular,
                                            TransferKeyword::Soulshift(_) => {
                                                PlayerKeyword::Soulshift
                                            }
                                        })
                                    }
                                    _ => None,
                                },
                                [spellwake_engine::program::Instruction::MutateObject(spec)] => {
                                    match &spec.op {
                                        spellwake_engine::toolbox::ObjectMutation::ResolveGrowth(
                                            key,
                                        ) => {
                                            use spellwake_engine::program::GrowthKeyword;
                                            Some(match key {
                                                GrowthKeyword::Mentor => PlayerKeyword::Mentor,
                                                GrowthKeyword::Increment => {
                                                    PlayerKeyword::Increment
                                                }
                                                GrowthKeyword::Evolve => PlayerKeyword::Evolve,
                                                GrowthKeyword::Backup { .. } => {
                                                    PlayerKeyword::Backup
                                                }
                                            })
                                        }
                                        _ => None,
                                    }
                                }
                                _ => None,
                            },
                        }
                        }),
                )
                .chain((current.exalted_instances() > 0).then_some(PlayerKeyword::Exalted))
                .chain(
                    current
                        .printed_text
                        .triggered
                        .iter()
                        .filter(|a| current.abilities.triggered.contains(&a.id))
                        .filter_map(|a| {
                            use spellwake_engine::program::TokenKeyword;
                            TokenKeyword::from_ability(a, source.execution().creature_vocabulary())
                                .map(|k| match k {
                                    TokenKeyword::Afterlife => PlayerKeyword::Afterlife,
                                    TokenKeyword::Fabricate => PlayerKeyword::Fabricate,
                                })
                        }),
                )
                .chain(current.combat_trigger_keywords().map(|ability| {
                    use spellwake_engine::program::CombatTriggerKeyword;
                    match ability {
                        CombatTriggerKeyword::Decayed => PlayerKeyword::Decayed,
                        CombatTriggerKeyword::Mobilize(_) => PlayerKeyword::Mobilize,
                        CombatTriggerKeyword::Ingest => PlayerKeyword::Ingest,
                        CombatTriggerKeyword::Poisonous(_) => PlayerKeyword::Poisonous,
                        CombatTriggerKeyword::Afflict(_) => PlayerKeyword::Afflict,
                        CombatTriggerKeyword::Dethrone => PlayerKeyword::Dethrone,
                        CombatTriggerKeyword::Melee => PlayerKeyword::Melee,
                        CombatTriggerKeyword::DoubleTeam => PlayerKeyword::DoubleTeam,
                        CombatTriggerKeyword::Renown(_) => PlayerKeyword::Renown,
                        CombatTriggerKeyword::Training => PlayerKeyword::Training,
                        CombatTriggerKeyword::Prowess => PlayerKeyword::Prowess,
                        CombatTriggerKeyword::BattleCry => PlayerKeyword::BattleCry,
                        CombatTriggerKeyword::Bushido(_) => PlayerKeyword::Bushido,
                        CombatTriggerKeyword::Flanking => PlayerKeyword::Flanking,
                        CombatTriggerKeyword::Frenzy(_) => PlayerKeyword::Frenzy,
                        CombatTriggerKeyword::Rampage(_) | CombatTriggerKeyword::ArtRampage(_) => {
                            PlayerKeyword::Rampage
                        }
                    }
                }))
                .filter(|kw| seen.insert(*kw))
                .collect()
        };
        let removed_keywords: Vec<PlayerKeyword> = if abilities_removed {
            Vec::new()
        } else {
            let mut seen = std::collections::BTreeSet::new();
            current
                .printed_text
                .printed_keywords
                .iter()
                .copied()
                .filter(|kw| !current.keywords.contains(kw))
                .filter_map(keyword)
                .filter(|kw| !projected_keywords.contains(kw) && seen.insert(*kw))
                .collect()
        };
        let properties = PlayerPublicProperties {
            chosen_creature_type: source
                .execution()
                .entry_creature_type(id)
                .map(|kind| {
                    source
                        .execution()
                        .creature_vocabulary()
                        .label(kind)
                        .ok_or(NativeProjectionError::MissingNativeValue)
                        .and_then(|label| {
                            PlayerCreatureTypeLabel::try_from(label.to_owned())
                                .map_err(|_| NativeProjectionError::InvalidSnapshot)
                        })
                })
                .transpose()?,
            renowned: source.execution().renowned_objects().contains(&id),
            abilities_removed,
            card_types: current
                .current_types
                .iter()
                .copied()
                .map(card_type)
                .collect(),
            supertypes: current
                .current_supertypes
                .iter()
                .copied()
                .filter_map(supertype)
                .collect(),
            creature_types: current
                .current_creature_subtypes
                .iter()
                .map(|id| {
                    source
                        .execution()
                        .creature_vocabulary()
                        .label(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)
                        .and_then(|label| {
                            PlayerCreatureTypeLabel::try_from(label.to_owned())
                                .map_err(|_| NativeProjectionError::InvalidSnapshot)
                        })
                })
                .collect::<Result<_, _>>()?,
            land_types: current
                .current_land_subtypes
                .iter()
                .copied()
                .filter_map(land_type)
                .collect(),
            artifact_types: if current
                .current_types
                .contains(&spellwake_engine::program::CardType::Artifact)
            {
                current
                    .current_artifact_subtypes
                    .iter()
                    .map(|kind| kind.wire_label().to_owned())
                    .collect()
            } else {
                Vec::new()
            },
            planeswalker_types: current
                .current_planeswalker_subtypes
                .iter()
                .map(|kind| format!("{kind:?}"))
                .collect(),
            enchantment_types: current
                .current_enchantment_subtypes
                .iter()
                .map(|kind| kind.wire_label().to_owned())
                .collect(),
            spell_types: current
                .current_spell_subtypes
                .iter()
                .filter_map(|kind| match kind {
                    spellwake_engine::program::SpellSubtype::Arcane => {
                        Some(PlayerSpellSubtype::Arcane)
                    }
                    spellwake_engine::program::SpellSubtype::Adventure => {
                        Some(PlayerSpellSubtype::Adventure)
                    }
                    spellwake_engine::program::SpellSubtype::Lesson => {
                        Some(PlayerSpellSubtype::Lesson)
                    }
                    spellwake_engine::program::SpellSubtype::Trap => Some(PlayerSpellSubtype::Trap),
                    spellwake_engine::program::SpellSubtype::Omen => Some(PlayerSpellSubtype::Omen),
                    spellwake_engine::program::SpellSubtype::Vengeance => None,
                })
                .collect(),
            colors: current.current_colors.iter().copied().map(color).collect(),
            keywords: projected_keywords,
            removed_keywords,
            power: current
                .power_toughness
                .as_ref()
                .map(|value| value.derived.power.clone()),
            toughness: current
                .power_toughness
                .as_ref()
                .map(|value| value.derived.toughness.clone()),
            base_power: current
                .power_toughness
                .as_ref()
                .map(|value| value.base.power.clone()),
            base_toughness: current
                .power_toughness
                .as_ref()
                .map(|value| value.base.toughness.clone()),
        };
        let commander = physical
            .card_id()
            .and_then(|id| source.execution().commander_record(id))
            .map(|record| {
                let combat_damage = record
                    .combat_damage()
                    .iter()
                    .map(|(&seat, amount)| {
                        Ok(PlayerCommanderDamage {
                            loss_threshold: source
                                .execution()
                                .commander_damage_threshold()
                                .map(quantity)
                                .transpose()?,
                            seat_id: self.app_seat(seat)?,
                            amount: quantity(amount)?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                Ok::<_, NativeProjectionError>(PlayerCommanderView {
                    command_zone_casts: quantity(record.command_zone_casts())?,
                    combat_damage,
                })
            })
            .transpose()?;
        let adventure_face = if may_look {
            source
                .execution()
                .printed_face(physical)
                .and_then(|program| program.adventure.as_deref())
                .map(|face| {
                    self.display
                        .object(physical, face)
                        .map(|view| view.characteristics)
                })
                .transpose()?
        } else {
            None
        };
        let split_faces = if may_look {
            source
                .execution()
                .printed_face(physical)
                .and_then(|p| p.split.as_ref())
                .map(|split| {
                    Ok::<_, NativeProjectionError>([
                        self.display.object(physical, &split.left)?.characteristics,
                        self.display.object(physical, &split.right)?.characteristics,
                    ])
                })
                .transpose()?
        } else {
            None
        };
        let transform_face = if may_look {
            source
                .execution()
                .opposite_physical_face(id)
                .map(|other| {
                    self.display
                        .object(physical, other)
                        .map(|view| PlayerTransformFace {
                            back_face_up: physical.transformed(),
                            opposite: view.characteristics,
                        })
                })
                .transpose()?
        } else {
            None
        };
        let protector_seat_id = if physical.zone() == ObjectZone::Battlefield
            && current.has_type(spellwake_engine::program::CardType::Battle)
        {
            source
                .execution()
                .battle_protector(id)
                .map(|seat| self.app_seat(seat))
                .transpose()?
        } else {
            None
        };
        Ok(PlayerObject {
            ring_bearer: current.zone == ObjectZone::Battlefield && current.is_ring_bearer,
            goaded: current.zone == ObjectZone::Battlefield && source.execution().is_goaded(id),
            space_sector: if current.zone == ObjectZone::Battlefield {
                source.execution().space_sector(id)
            } else {
                None
            },
            revealed_companion: source.execution().revealed_companion(physical.owner()) == Some(id),
            times_mutated: (physical.times_mutated() > 0)
                .then(|| count(physical.times_mutated()))
                .transpose()?,
            protector_seat_id,
            adventure_face,
            split_faces,
            transform_face,
            commander,
            exile_mana: if self.spectator.is_some() {
                None
            } else {
                source
                    .execution()
                    .flexible_exile_mana(id, self.scope.binding.actor)
                    .map(|any_type| {
                        if any_type {
                            crate::player_wire::ExileManaPermission::AnyType
                        } else {
                            crate::player_wire::ExileManaPermission::AnyColor
                        }
                    })
            },
            may_play_from_library: self.spectator.is_none()
                && matches!(physical.zone(),ObjectZone::Library(owner)
                if source.execution().window().cards().library(owner).first()==Some(&id) && source.execution().library_top_access(&self.evaluated,owner,self.scope.binding.actor).playable),
            free_exile_types: if self.spectator.is_some() {
                vec![]
            } else {
                source
                    .execution()
                    .free_exile_types(id, self.scope.binding.actor)
                    .into_iter()
                    .map(card_type)
                    .collect()
            },
            may_cast_free_from_exile: self.spectator.is_none()
                && source
                    .execution()
                    .may_cast_free_from_exile(id, self.scope.binding.actor),
            may_play_from_exile: self.spectator.is_none()
                && (source
                    .execution()
                    .may_play_from_exile(id, self.scope.binding.actor)
                    || source
                        .execution()
                        .may_cast_from_granted_exile(id, self.scope.binding.actor)),
            handle,
            zone: zone.clone(),
            owner_seat_id: self.app_seat(physical.owner())?,
            controller_seat_id: current
                .controller
                .map(|seat| self.app_seat(seat))
                .transpose()?,
            identity,
            face_down,
            face_down_order,
            exiled_face_down: exiled_face_down_viewer.is_some(),
            face_up_options,
            foretold_on_turn: foretold
                .map(|turn| {
                    RulesCount::try_from(turn.to_string())
                        .map_err(|_| NativeProjectionError::InvalidSnapshot)
                })
                .transpose()?,
            public_properties: (foretold.is_none() && exiled_face_down_viewer.is_none())
                .then_some(properties),
            tapped: physical.tapped().unwrap_or(false),
            counters,
            abilities,
            damage_marked: quantity(
                &source
                    .execution()
                    .battlefield_marked_damage(id)
                    .unwrap_or_else(|| 0.into()),
            )?,
            saddled: current.saddled,
            bestowed: source.execution().is_bestowed(id),
            warped_on_turn: source
                .execution()
                .warped_on(id)
                .map(|turn| {
                    RulesCount::try_from(turn.to_string())
                        .map_err(|_| NativeProjectionError::InvalidSnapshot)
                })
                .transpose()?,
            plotted_on_turn: source
                .execution()
                .plotted_on(id)
                .map(|turn| {
                    RulesCount::try_from(turn.to_string())
                        .map_err(|_| NativeProjectionError::InvalidSnapshot)
                })
                .transpose()?,
            attached_to: current
                .attached_to
                .map(|host| {
                    VisibleSubject::try_from(self.target(host)?)
                        .map_err(|_| NativeProjectionError::MissingNativeValue)
                })
                .transpose()?,
        })
    }
    fn stack_entries(&mut self) -> Result<Vec<PlayerStackEntry>, NativeProjectionError> {
        let source = self.scope.source;
        let mut result = vec![];
        for entry in source.execution().window().entries() {
            let source_id = match entry.kind() {
                StackKind::CardSpell(id) => Some(*id),
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    Some(source.id())
                }
                StackKind::Speed
                | StackKind::Monarch
                | StackKind::DelayedCopy { .. }
                | StackKind::Emblem { .. }
                | StackKind::SpellCopy { .. } => None,
            };
            let source_object = match source_id.filter(|id| self.visible.contains(id)) {
                Some(id) => Some(self.visible_object(id)?),
                None => match entry.kind() {
                    StackKind::ActivatedAbility { source: snap }
                    | StackKind::TriggeredAbility { source: snap }
                        if snap.face_down().is_none() =>
                    {
                        if let Some(card_id) = snap.card_id() {
                            let cards = source.execution().window().cards();
                            let current_id = self.visible.iter().copied().find(|&vid| {
                                cards.get(vid).is_some_and(|obj| {
                                    obj.face_down().is_none() && obj.card_id() == Some(card_id)
                                })
                            });
                            current_id.map(|id| self.visible_object(id)).transpose()?
                        } else {
                            None
                        }
                    }
                    _ => None,
                },
            };
            let mut targets = vec![];
            let mut unavailable = 0usize;
            for bound in entry.targets().targets() {
                let target = bound.choice().target;
                let visible = match target {
                    spellwake_engine::targets::TargetRef::Object(id) => self.visible.contains(&id),
                    spellwake_engine::targets::TargetRef::Stack(id) => source
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .any(|value| value.id() == id),
                    spellwake_engine::targets::TargetRef::Player(seat) => self
                        .scope
                        .binding
                        .seats
                        .iter()
                        .any(|value| value.native_seat == seat),
                };
                if visible {
                    targets.push(self.target(target)?);
                } else {
                    unavailable = unavailable
                        .checked_add(1)
                        .ok_or(NativeProjectionError::InvalidSnapshot)?;
                }
            }
            if targets.len().checked_add(unavailable) != Some(entry.targets().targets().len()) {
                return Err(NativeProjectionError::InvalidSnapshot);
            }
            let mut visible_contributors = Vec::new();
            for &member in entry.power_contributors() {
                if self.visible.contains(&member) {
                    visible_contributors.push(self.visible_object(member)?);
                }
            }
            result.push(PlayerStackEntry {
                newest: false,
                awaiting_payment: matches!(entry.kind(), StackKind::CardSpell(id)
                    if source.pending_decision().is_some_and(|pending|
                        matches!(pending.frame(), spellwake_engine::game::RuleFrame::CastRecovery(frame) if frame.spell()==*id))),
                copy_of: match entry.kind() {
                    StackKind::SpellCopy { copied_from, .. }
                        if source
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .any(|original| original.id() == *copied_from) =>
                    {
                        Some(self.issue(NativeReference::Stack(*copied_from))?)
                    }
                    _ => None,
                },
                oracle_text: entry.oracle_text().map(str::to_owned).or_else(|| {
                    use spellwake_engine::emblem::EmblemDefinition;
                    let StackKind::Emblem { emblem } = entry.kind() else { return None };
                    let value = source.execution().emblems().find(|e| e.id == *emblem)?;
                    match &value.definition {
                        EmblemDefinition::SacrificeCreatureGainLifeDraw => Some(
                            "You gain X life and draw X cards, where X is the sacrificed creature’s power.".into()),
                        EmblemDefinition::UpkeepDamage { amount } => Some(
                            format!("This emblem deals {} damage to you.",String::from(amount.clone()))),
                        EmblemDefinition::SpellcastDamage { amount, .. } => Some(
                            format!("This emblem deals {} damage to any target.",String::from(amount.clone()))),
                        _ => None,
                    }
                }),
                chosen_x: entry.chosen_x().map(quantity).transpose()?,
                modes: source.execution().chosen_spell_modes(entry.id()).collect(),
                visible_contributors,
                handle: self.issue(NativeReference::Stack(entry.id()))?,
                controller_seat_id: self.app_seat(entry.controller())?,
                source_object,
                label: match entry.kind() {
                    StackKind::Speed => "Increase speed".into(),
                    StackKind::Monarch => "Monarch ability".into(),
                    StackKind::DelayedCopy { .. } => "Delayed triggered ability".into(),
                    StackKind::SpellCopy { .. } => source
                        .execution()
                        .stack_copiable_names(entry.id())
                        .and_then(|names| names.iter().next())
                        .map(|name| format!("{} (copy)", name.as_str()))
                        .filter(|name| name.len() <= 128)
                        .unwrap_or_else(|| "Spell copy".to_owned()),
                    StackKind::Emblem { .. } => "Emblem ability".into(),
                    StackKind::CardSpell(id)
                        if source
                            .execution()
                            .window()
                            .cards()
                            .get(*id)
                            .is_some_and(|o| o.face_down().is_some()) =>
                    {
                        "Face-down creature spell".into()
                    }
                    StackKind::ActivatedAbility { source } if source.face_down().is_some() => {
                        "Activated ability".into()
                    }
                    StackKind::TriggeredAbility { source } if source.face_down().is_some() => {
                        "Triggered ability".into()
                    }
                    _ => self.display.stack(
                        entry,
                        source.execution().stack_body(entry.id()),
                        source.execution().execution_bindings(entry.id()),
                    )?,
                },
                targets,
                unavailable_targets: count(unavailable)?,
            });
        }
        // The client always presents the next entry at the front (last).
        // Preserve which controller acted most recently for yield policies.
        if result.len() > 1 && source.execution().stack_resolves_oldest_first() {
            result.reverse();
            result[0].newest = true;
        }
        Ok(result)
    }
    fn object_label(&self, handle: &PlayerHandle) -> Result<String, NativeProjectionError> {
        self.objects
            .iter()
            .find(|value| &value.handle == handle)
            .map(|value| match &value.identity {
                PlayerObjectIdentity::Known {
                    characteristics, ..
                } => characteristics.name.clone(),
                PlayerObjectIdentity::Concealed {} => "Face-down card".into(),
            })
            .ok_or(NativeProjectionError::HiddenReference)
    }
}

/// Establish the supported public damage-source role before a description lookup.
/// Captured public evidence need not still have a current physical incarnation.
pub(super) fn ensure_public_damage_source(
    source: &spellwake_engine::damage::DamageSource,
    actor: SeatId,
) -> Result<(), NativeProjectionError> {
    if let spellwake_engine::damage::DamageSource::Object { object, .. } = source
        && (matches!(object.zone(), ObjectZone::Library(_))
            || matches!(object.zone(), ObjectZone::Hand(seat) if seat != actor))
    {
        return Err(NativeProjectionError::HiddenReference);
    }
    Ok(())
}

fn project_color_to_mana(color: spellwake_engine::characteristics::Color) -> ManaColor {
    match color {
        spellwake_engine::characteristics::Color::White => ManaColor::White,
        spellwake_engine::characteristics::Color::Blue => ManaColor::Blue,
        spellwake_engine::characteristics::Color::Black => ManaColor::Black,
        spellwake_engine::characteristics::Color::Red => ManaColor::Red,
        spellwake_engine::characteristics::Color::Green => ManaColor::Green,
    }
}

fn project_color_mask(mask: spellwake_engine::program::ColorMask) -> Vec<ManaColor> {
    use spellwake_engine::characteristics::Color;
    [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ]
    .into_iter()
    .filter(|color| mask.contains(*color))
    .map(project_color_to_mana)
    .collect()
}

fn project_card_type_mask(mask: spellwake_engine::program::CardTypeMask) -> Vec<PlayerCardType> {
    use spellwake_engine::program::CardType;
    [
        CardType::Battle,
        CardType::Planeswalker,
        CardType::Land,
        CardType::Artifact,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Kindred,
        CardType::Instant,
        CardType::Sorcery,
        CardType::Stickers,
    ]
    .into_iter()
    .filter(|kind| mask.contains(*kind))
    .map(project_card_type_to_wire)
    .collect()
}

fn project_supertype_mask(mask: spellwake_engine::program::SupertypeMask) -> Vec<String> {
    use spellwake_engine::program::{Supertype, SupertypeMask};
    [
        Supertype::Basic,
        Supertype::Legendary,
        Supertype::Ongoing,
        Supertype::Snow,
        Supertype::World,
    ]
    .into_iter()
    .filter(|kind| mask.union(SupertypeMask::from_supertype(*kind)) == mask)
    .map(|kind| kind.wire_label().to_owned())
    .collect()
}

fn project_protection_clause(
    clause: spellwake_engine::characteristics::ProtectionClause,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<crate::player_wire::PlayerProtectionClause, NativeProjectionError> {
    use crate::player_wire::{
        PlayerProtectionClause, PlayerProtectionColorFilter, PlayerProtectionFlag,
        PlayerProtectionSubtype,
    };
    use spellwake_engine::{
        characteristics::ProtectionClause,
        program::{ObjectColorFilter, SingleSubtype},
    };
    const FLAG_PAIRS: [(u64, PlayerProtectionFlag); 25] = [
        (
            ProtectionClause::FLAG_ODD_MV,
            PlayerProtectionFlag::OddManaValue,
        ),
        (
            ProtectionClause::FLAG_EVEN_MV,
            PlayerProtectionFlag::EvenManaValue,
        ),
        (ProtectionClause::FLAG_TAPPED, PlayerProtectionFlag::Tapped),
        (
            ProtectionClause::FLAG_UNTAPPED,
            PlayerProtectionFlag::Untapped,
        ),
        (ProtectionClause::FLAG_TOKEN, PlayerProtectionFlag::Token),
        (
            ProtectionClause::FLAG_NONTOKEN,
            PlayerProtectionFlag::Nontoken,
        ),
        (
            ProtectionClause::FLAG_COMMANDER,
            PlayerProtectionFlag::Commander,
        ),
        (
            ProtectionClause::FLAG_NONCOMMANDER,
            PlayerProtectionFlag::Noncommander,
        ),
        (
            ProtectionClause::FLAG_HISTORIC,
            PlayerProtectionFlag::Historic,
        ),
        (
            ProtectionClause::FLAG_MODIFIED,
            PlayerProtectionFlag::Modified,
        ),
        (
            ProtectionClause::FLAG_ENCHANTED,
            PlayerProtectionFlag::Enchanted,
        ),
        (
            ProtectionClause::FLAG_EQUIPPED,
            PlayerProtectionFlag::Equipped,
        ),
        (
            ProtectionClause::FLAG_CONTROLLER_OPPONENT,
            PlayerProtectionFlag::ControllerOpponent,
        ),
        (
            ProtectionClause::FLAG_CONTROLLER_YOU,
            PlayerProtectionFlag::ControllerYou,
        ),
        (
            ProtectionClause::FLAG_CONTROLLER_NOT_YOU,
            PlayerProtectionFlag::ControllerNotYou,
        ),
        (
            ProtectionClause::FLAG_IS_ABILITY,
            PlayerProtectionFlag::IsAbility,
        ),
        (
            ProtectionClause::FLAG_IS_SPELL,
            PlayerProtectionFlag::IsSpell,
        ),
        (
            ProtectionClause::FLAG_IS_PERMANENT,
            PlayerProtectionFlag::IsPermanent,
        ),
        (
            ProtectionClause::FLAG_COMMANDER_COLOR,
            PlayerProtectionFlag::CommanderColor,
        ),
        (
            ProtectionClause::FLAG_CHOSEN_COLOR,
            PlayerProtectionFlag::ChosenColor,
        ),
        (
            ProtectionClause::FLAG_CHOSEN_CARD_TYPE,
            PlayerProtectionFlag::ChosenCardType,
        ),
        (
            ProtectionClause::FLAG_CHOSEN_CREATURE_TYPE,
            PlayerProtectionFlag::ChosenCreatureType,
        ),
        (
            ProtectionClause::FLAG_CHOSEN_NAME,
            PlayerProtectionFlag::ChosenName,
        ),
        (
            ProtectionClause::FLAG_CHOSEN_PLAYER,
            PlayerProtectionFlag::ChosenPlayer,
        ),
        (
            ProtectionClause::FLAG_FORBID_SUBTYPE,
            PlayerProtectionFlag::ForbidSubtype,
        ),
    ];
    let mut known_mask = ProtectionClause::FLAG_HAS_MV_MAX;
    let mut flags = Vec::new();
    for (bit, wire_flag) in FLAG_PAIRS {
        known_mask |= bit;
        if (clause.flags & bit) != 0 {
            flags.push(wire_flag);
        }
    }
    if (clause.flags & !known_mask) != 0 {
        return Err(NativeProjectionError::InvalidSnapshot);
    }
    let color = match clause.color {
        ObjectColorFilter::Any => PlayerProtectionColorFilter::Any,
        ObjectColorFilter::Colorless => PlayerProtectionColorFilter::Colorless,
        ObjectColorFilter::Colored => PlayerProtectionColorFilter::Colored,
        ObjectColorFilter::Multicolored => PlayerProtectionColorFilter::Multicolored,
        ObjectColorFilter::Monocolored => PlayerProtectionColorFilter::Monocolored,
        ObjectColorFilter::Mask { any_of, none_of } => PlayerProtectionColorFilter::Mask {
            any_of: project_color_mask(any_of),
            none_of: project_color_mask(none_of),
        },
        ObjectColorFilter::ColorCount { .. } | ObjectColorFilter::ControllerChosenColor { .. } => {
            return Err(NativeProjectionError::InvalidSnapshot);
        }
    };
    let subtype = clause
        .subtype
        .map(|sub| -> Result<_, NativeProjectionError> {
            match sub {
                SingleSubtype::Creature(id) => {
                    let label = vocabulary
                        .label(id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    Ok(PlayerProtectionSubtype::Creature {
                        subtype: PlayerCreatureTypeLabel::try_from(label.to_owned())
                            .map_err(|_| NativeProjectionError::InvalidSnapshot)?,
                    })
                }
                SingleSubtype::Land(kind) => Ok(PlayerProtectionSubtype::Land {
                    subtype: kind.wire_label().to_owned(),
                }),
                SingleSubtype::Artifact(kind) => Ok(PlayerProtectionSubtype::Artifact {
                    subtype: kind.wire_label().to_owned(),
                }),
                SingleSubtype::Enchantment(kind) => Ok(PlayerProtectionSubtype::Enchantment {
                    subtype: kind.wire_label().to_owned(),
                }),
                SingleSubtype::Planeswalker(kind) => Ok(PlayerProtectionSubtype::Planeswalker {
                    subtype: kind.label().to_owned(),
                }),
                SingleSubtype::Spell(kind) => Ok(PlayerProtectionSubtype::Spell {
                    subtype: kind.wire_label().to_owned(),
                }),
                SingleSubtype::Aura => Ok(PlayerProtectionSubtype::Aura),
            }
        })
        .transpose()?;
    Ok(PlayerProtectionClause {
        any_types: project_card_type_mask(clause.any_types),
        required_types: project_card_type_mask(clause.required_types),
        forbidden_types: project_card_type_mask(clause.forbidden_types),
        required_supertypes: project_supertype_mask(clause.required_supertypes),
        forbidden_supertypes: project_supertype_mask(clause.forbidden_supertypes),
        color,
        subtype,
        mana_value_min: (clause.mana_value_min > 0).then_some(clause.mana_value_min),
        mana_value_max: ((clause.flags & ProtectionClause::FLAG_HAS_MV_MAX) != 0)
            .then_some(clause.mana_value_max),
        flags,
    })
}

pub(super) fn project_restricted_mana_spend(
    kind: spellwake_engine::mana::ManaType,
    restriction: &spellwake_engine::mana::ManaRestriction,
    amount: &spellwake_contracts::RulesInteger,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: impl Fn(SeatId) -> Result<Uuid, NativeProjectionError>,
) -> Result<crate::player_wire::PlayerRestrictedManaSpend, NativeProjectionError> {
    use crate::player_wire::{PlayerManaRestriction, PlayerRestrictedManaSpend};
    use spellwake_engine::mana::ManaRestriction;
    let project = |restriction: &ManaRestriction| -> Result<_, NativeProjectionError> {
        Ok(crate::player_wire::PlayerManaLimit {
            restriction: match restriction {
                ManaRestriction::SpellWithFlashbackFromGraveyard => {
                    PlayerManaRestriction::SpellWithFlashbackFromGraveyard
                }
                ManaRestriction::PlaneswalkerSpell => PlayerManaRestriction::PlaneswalkerSpell,
                ManaRestriction::ColorlessSpell => PlayerManaRestriction::ColorlessSpell,
                ManaRestriction::CommanderSpell => PlayerManaRestriction::CommanderSpell,
                ManaRestriction::ColorlessEldraziSpellOrAbility => {
                    PlayerManaRestriction::ColorlessEldraziSpellOrAbility
                }
                ManaRestriction::NoncreatureSpell => PlayerManaRestriction::NoncreatureSpell,
                ManaRestriction::ArtifactSpellOrAbility => {
                    PlayerManaRestriction::ArtifactSpellOrAbility
                }
                ManaRestriction::NotNonartifactSpell => PlayerManaRestriction::NotNonartifactSpell,
                ManaRestriction::CreatureSpell => PlayerManaRestriction::CreatureSpell,
                ManaRestriction::CreatureSpellOfTypeUncounterable(_) => {
                    PlayerManaRestriction::CreatureSpellOfTypeUncounterable
                }
                ManaRestriction::CreatureSpellOfType(_) => {
                    PlayerManaRestriction::CreatureSpellOfType
                }
                ManaRestriction::CreatureSpellOrAbilityOfType(_) => {
                    PlayerManaRestriction::CreatureSpellOrAbilityOfType
                }
                ManaRestriction::InstantOrSorcerySpell => {
                    PlayerManaRestriction::InstantOrSorcerySpell
                }
                ManaRestriction::ArtifactSpell => PlayerManaRestriction::ArtifactSpell,
                ManaRestriction::ArtifactAbility => PlayerManaRestriction::ArtifactAbility,
                ManaRestriction::ArtifactSpellOrAnyAbility => {
                    PlayerManaRestriction::ArtifactSpellOrAnyAbility
                }
                ManaRestriction::ActivatedAbility => PlayerManaRestriction::ActivatedAbility,
                ManaRestriction::CastSpell => PlayerManaRestriction::CastSpell,
                ManaRestriction::NotSpellFromHand => PlayerManaRestriction::NotSpellFromHand,
                ManaRestriction::CostContainingX => PlayerManaRestriction::CostContainingX,
                ManaRestriction::LegendarySpell => PlayerManaRestriction::LegendarySpell,
                ManaRestriction::MulticoloredSpell => PlayerManaRestriction::MulticoloredSpell,
                ManaRestriction::EnchantmentSpell => PlayerManaRestriction::EnchantmentSpell,
                ManaRestriction::CreatureSpellOrAbility => {
                    PlayerManaRestriction::CreatureSpellOrAbility
                }
                ManaRestriction::ColoredSpellWithoutX => {
                    PlayerManaRestriction::ColoredSpellWithoutX
                }
                ManaRestriction::InstantOrSorceryOrForetell => {
                    PlayerManaRestriction::InstantOrSorceryOrForetell
                }
                ManaRestriction::SpellWithMinManaValue(_) => {
                    PlayerManaRestriction::SpellWithMinManaValue
                }
                ManaRestriction::CreatureSpellWithMinManaValue(_) => {
                    PlayerManaRestriction::CreatureSpellWithMinManaValue
                }
                ManaRestriction::HistoricSpell => PlayerManaRestriction::HistoricSpell,
                ManaRestriction::CreatureOrPlaneswalkerSpell => {
                    PlayerManaRestriction::CreatureOrPlaneswalkerSpell
                }
                ManaRestriction::CreatureAbility => PlayerManaRestriction::CreatureAbility,
                ManaRestriction::PermanentSpell => PlayerManaRestriction::PermanentSpell,
                ManaRestriction::SpellFromGraveyardOrExile => {
                    PlayerManaRestriction::SpellFromGraveyardOrExile
                }
                ManaRestriction::EquipmentOrEquipAbility => {
                    PlayerManaRestriction::EquipmentOrEquipAbility
                }
                ManaRestriction::SpellWithMinManaValueOrX(_) => {
                    PlayerManaRestriction::SpellWithMinManaValueOrX
                }
                ManaRestriction::CreatureSpellWithMinManaValueOrX(_) => {
                    PlayerManaRestriction::CreatureSpellWithMinManaValueOrX
                }
                ManaRestriction::CreatureOrEnchantmentSpell => {
                    PlayerManaRestriction::CreatureOrEnchantmentSpell
                }
                ManaRestriction::Predicate(_) => PlayerManaRestriction::Predicate,
                ManaRestriction::NthSpellInTurn(_) => PlayerManaRestriction::NthSpellInTurn,
                ManaRestriction::UnCosts => PlayerManaRestriction::UnCosts,
                ManaRestriction::SpellWithWatermark => PlayerManaRestriction::SpellWithWatermark,
                ManaRestriction::SpellSharingWatermarkWithSource
                | ManaRestriction::SpellWithMatchingWatermark(_) => {
                    PlayerManaRestriction::SpellSharingWatermarkWithSource
                }
                ManaRestriction::Intersection(..) => {
                    return Err(NativeProjectionError::InvalidSnapshot);
                }
            },
            spell_number: match restriction {
                ManaRestriction::NthSpellInTurn(n) => Some(*n),
                _ => None,
            },
            source_watermark: match restriction {
                ManaRestriction::SpellWithMatchingWatermark(mark) => Some(mark.clone()),
                _ => None,
            },
            creature_type: match restriction {
                ManaRestriction::CreatureSpellOfTypeUncounterable(Some(kind))
                | ManaRestriction::CreatureSpellOfType(Some(kind))
                | ManaRestriction::CreatureSpellOrAbilityOfType(Some(kind)) => Some(
                    PlayerCreatureTypeLabel::try_from(
                        vocabulary
                            .label(*kind)
                            .ok_or(NativeProjectionError::MissingNativeValue)?
                            .to_owned(),
                    )
                    .map_err(|_| NativeProjectionError::InvalidSnapshot)?,
                ),
                _ => None,
            },
            min_mana_value: match restriction {
                ManaRestriction::SpellWithMinManaValue(n)
                | ManaRestriction::CreatureSpellWithMinManaValue(n)
                | ManaRestriction::SpellWithMinManaValueOrX(n)
                | ManaRestriction::CreatureSpellWithMinManaValueOrX(n) => Some(*n),
                _ => None,
            },
            predicate: match restriction {
                ManaRestriction::Predicate(pred) => {
                    Some(project_mana_predicate(pred, vocabulary, &resolve_seat)?)
                }
                _ => None,
            },
        })
    };
    let (primary, additional_restriction) = match restriction {
        ManaRestriction::Intersection(source, grant) => {
            (project(source)?, Some(Box::new(project(grant)?)))
        }
        single => (project(single)?, None),
    };
    Ok(PlayerRestrictedManaSpend {
        color: mana(kind),
        amount: quantity(amount)?,
        restriction: primary.restriction,
        spell_number: primary.spell_number,
        source_watermark: primary.source_watermark,
        creature_type: primary.creature_type,
        min_mana_value: primary.min_mana_value,
        predicate: primary.predicate,
        additional_restriction,
    })
}

fn project_card_type_to_wire(kind: spellwake_engine::program::CardType) -> PlayerCardType {
    match kind {
        spellwake_engine::program::CardType::Battle => PlayerCardType::Battle,
        spellwake_engine::program::CardType::Planeswalker => PlayerCardType::Planeswalker,
        spellwake_engine::program::CardType::Land => PlayerCardType::Land,
        spellwake_engine::program::CardType::Artifact => PlayerCardType::Artifact,
        spellwake_engine::program::CardType::Creature => PlayerCardType::Creature,
        spellwake_engine::program::CardType::Enchantment => PlayerCardType::Enchantment,
        spellwake_engine::program::CardType::Kindred => PlayerCardType::Kindred,
        spellwake_engine::program::CardType::Instant => PlayerCardType::Instant,
        spellwake_engine::program::CardType::Sorcery => PlayerCardType::Sorcery,
        spellwake_engine::program::CardType::Stickers => PlayerCardType::Stickers,
        spellwake_engine::program::CardType::Emblem => PlayerCardType::Emblem,
        spellwake_engine::program::CardType::Plane => PlayerCardType::Plane,
        spellwake_engine::program::CardType::Phenomenon => PlayerCardType::Phenomenon,
        spellwake_engine::program::CardType::Scheme => PlayerCardType::Scheme,
        spellwake_engine::program::CardType::Conspiracy => PlayerCardType::Conspiracy,
        spellwake_engine::program::CardType::Dungeon => PlayerCardType::Dungeon,
        spellwake_engine::program::CardType::HelperCard
        | spellwake_engine::program::CardType::Boss
        | spellwake_engine::program::CardType::Event => PlayerCardType::HelperCard,
    }
}

fn project_spell_mana_clause(
    c: &spellwake_engine::mana::SpellManaClause,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<crate::player_wire::PlayerSpellManaClause, NativeProjectionError> {
    use crate::player_wire::{
        PlayerManaSpellKeyword, PlayerSpellCastMode, PlayerSpellColorRule, PlayerSpellManaClause,
    };
    use spellwake_engine::mana::{ManaSpellKeyword, SpellCastMode, SpellColorRule};
    Ok(PlayerSpellManaClause {
        card_type: c.card_type.map(project_card_type_to_wire),
        exclude_card_type: c.exclude_card_type.map(project_card_type_to_wire),
        supertype: c.supertype.map(|s| s.wire_label().to_owned()),
        creature_type: c
            .creature_type
            .map(|k| {
                let label = vocabulary
                    .label(k)
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                PlayerCreatureTypeLabel::try_from(label.to_owned())
                    .map_err(|_| NativeProjectionError::InvalidSnapshot)
            })
            .transpose()?,
        artifact_subtype: c.artifact_subtype.map(|s| s.wire_label().to_owned()),
        enchantment_subtype: c.enchantment_subtype.map(|s| s.wire_label().to_owned()),
        is_aura: c.is_aura,
        spell_subtype: c.spell_subtype.map(|s| s.wire_label().to_owned()),
        planeswalker_subtype: c.planeswalker_subtype.map(|s| s.label().to_owned()),
        color_rule: c.color_rule.map(|r| match r {
            SpellColorRule::Colorless => PlayerSpellColorRule::Colorless,
            SpellColorRule::Colored => PlayerSpellColorRule::Colored,
            SpellColorRule::ExactColor(col) => PlayerSpellColorRule::ExactColor {
                color: project_color_to_mana(col),
            },
            SpellColorRule::MonocoloredOf(col) => PlayerSpellColorRule::MonocoloredOf {
                color: project_color_to_mana(col),
            },
            SpellColorRule::Multicolored => PlayerSpellColorRule::Multicolored,
            SpellColorRule::ExactColorCount(count) => {
                PlayerSpellColorRule::ExactColorCount { count }
            }
        }),
        keyword: c.keyword.map(|k| match k {
            ManaSpellKeyword::Devoid => PlayerManaSpellKeyword::Devoid,
            ManaSpellKeyword::Freerunning => PlayerManaSpellKeyword::Freerunning,
            ManaSpellKeyword::Foretell => PlayerManaSpellKeyword::Foretell,
            ManaSpellKeyword::Flashback => PlayerManaSpellKeyword::Flashback,
            ManaSpellKeyword::Disturb => PlayerManaSpellKeyword::Disturb,
        }),
        cast_mode: c.cast_mode.map(|m| match m {
            SpellCastMode::FaceDown => PlayerSpellCastMode::FaceDown,
            SpellCastMode::Kicked => PlayerSpellCastMode::Kicked,
            SpellCastMode::Disturb => PlayerSpellCastMode::Disturb,
            SpellCastMode::FromGraveyard => PlayerSpellCastMode::FromGraveyard,
            SpellCastMode::FromExile => PlayerSpellCastMode::FromExile,
            SpellCastMode::NotFromHand => PlayerSpellCastMode::NotFromHand,
            SpellCastMode::NotOwned => PlayerSpellCastMode::NotOwned,
            SpellCastMode::SecondSpellThisTurn => PlayerSpellCastMode::SecondSpellThisTurn,
        }),
        no_abilities: c.no_abilities,
        min_mana_value: c.min_mana_value,
        max_mana_value: c.max_mana_value,
    })
}

fn project_mana_keyword(
    kw: spellwake_engine::characteristics::KeywordAbility,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: &impl Fn(SeatId) -> Result<Uuid, NativeProjectionError>,
) -> Result<crate::player_wire::PlayerManaKeyword, NativeProjectionError> {
    use crate::player_wire::{PlayerHexproofQuality, PlayerManaKeyword, PlayerProtectionQuality};
    use spellwake_engine::characteristics::{
        HexproofQuality, KeywordAbility, ProtectionFromQuality,
    };
    let subtype_label = |id: spellwake_contracts::creature_types::CreatureTypeId| {
        let label = vocabulary
            .label(id)
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        PlayerCreatureTypeLabel::try_from(label.to_owned())
            .map_err(|_| NativeProjectionError::InvalidSnapshot)
    };
    match kw {
        KeywordAbility::ProtectionFromSubtype(sub) => {
            Ok(PlayerManaKeyword::ProtectionFromSubtype {
                subtype: subtype_label(sub.subtype)?,
                creatures_only: sub.creatures_only,
                exclude_subtype: sub.exclude_subtype,
            })
        }
        KeywordAbility::ProtectionFrom(quality) => Ok(PlayerManaKeyword::ProtectionFrom {
            quality: match quality {
                ProtectionFromQuality::Colorless => PlayerProtectionQuality::Colorless,
                ProtectionFromQuality::Monocolored => PlayerProtectionQuality::Monocolored,
                ProtectionFromQuality::CardType(ct) => PlayerProtectionQuality::CardType {
                    card_type: project_card_type_to_wire(ct),
                },
                ProtectionFromQuality::Everything => PlayerProtectionQuality::Everything,
                ProtectionFromQuality::Player(seat) => PlayerProtectionQuality::Player {
                    seat_id: resolve_seat(seat)?,
                },
                ProtectionFromQuality::ManaValueAtMost(mana_value) => {
                    PlayerProtectionQuality::ManaValueAtMost { mana_value }
                }
                ProtectionFromQuality::ManaValueAtLeast(mana_value) => {
                    PlayerProtectionQuality::ManaValueAtLeast { mana_value }
                }
                ProtectionFromQuality::Snow => PlayerProtectionQuality::Snow,
                ProtectionFromQuality::LegendaryCreatures => {
                    PlayerProtectionQuality::LegendaryCreatures
                }
                ProtectionFromQuality::Opponents => PlayerProtectionQuality::Opponents,
                ProtectionFromQuality::OpponentCreatures => {
                    PlayerProtectionQuality::OpponentCreatures
                }
                ProtectionFromQuality::Clause(clause) => PlayerProtectionQuality::Clause {
                    clause: Box::new(project_protection_clause(clause, vocabulary)?),
                },
                ProtectionFromQuality::WithCounter(_) | ProtectionFromQuality::Dynamic(_) => {
                    return Err(NativeProjectionError::InvalidSnapshot);
                }
            },
        }),
        KeywordAbility::HexproofFrom(quality) => Ok(PlayerManaKeyword::HexproofFrom {
            quality: match quality {
                HexproofQuality::Color(col) => PlayerHexproofQuality::Color {
                    color: project_color_to_mana(col),
                },
                HexproofQuality::Monocolored => PlayerHexproofQuality::Monocolored,
                HexproofQuality::Multicolored => PlayerHexproofQuality::Multicolored,
                HexproofQuality::CardType(ct) => PlayerHexproofQuality::CardType {
                    card_type: project_card_type_to_wire(ct),
                },
                HexproofQuality::Subtype(sub) => PlayerHexproofQuality::Subtype {
                    subtype: subtype_label(sub)?,
                },
                HexproofQuality::ActivatedOrTriggeredAbility => {
                    PlayerHexproofQuality::ActivatedOrTriggeredAbility
                }
                HexproofQuality::EachOfItsColors => PlayerHexproofQuality::EachOfItsColors,
                HexproofQuality::ChosenColor => PlayerHexproofQuality::ChosenColor,
            },
        }),
        KeywordAbility::EscapeEqualToManaCost { exile } => {
            Ok(PlayerManaKeyword::EscapeEqualToManaCost { exile })
        }
        KeywordAbility::ForetellReduced { generic_discount } => {
            Ok(PlayerManaKeyword::ForetellReduced { generic_discount })
        }
        other => Ok(PlayerManaKeyword::Simple {
            keyword: keyword(other).ok_or(NativeBridgeError::Unsupported)?,
        }),
    }
}

fn project_mana_spend_rider(
    rider: &spellwake_engine::mana::ManaSpendRider,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: &impl Fn(SeatId) -> Result<Uuid, NativeProjectionError>,
) -> Result<crate::player_wire::PlayerManaSpendRider, NativeProjectionError> {
    use crate::player_wire::{PlayerManaSpendRider, PlayerManaSpendRiderKind};
    use spellwake_engine::mana::ManaSpendRiderKind;
    let spell_clauses = rider
        .spell_clauses
        .iter()
        .map(|c| project_spell_mana_clause(c, vocabulary))
        .collect::<Result<Vec<_>, NativeProjectionError>>()?;
    let kind = match rider.kind {
        ManaSpendRiderKind::CommanderEntryCounters => {
            PlayerManaSpendRiderKind::CommanderEntryCounters
        }
        ManaSpendRiderKind::SharedCommanderTypeScry => {
            PlayerManaSpendRiderKind::SharedCommanderTypeScry
        }
        ManaSpendRiderKind::CommanderCastCountScry => {
            PlayerManaSpendRiderKind::CommanderCastCountScry
        }
        ManaSpendRiderKind::CantBeCountered => PlayerManaSpendRiderKind::CantBeCountered,
        ManaSpendRiderKind::GrantKeyword {
            keyword,
            until_end_of_turn,
        } => PlayerManaSpendRiderKind::GrantKeyword {
            keyword: project_mana_keyword(keyword, vocabulary, resolve_seat)?,
            until_end_of_turn,
        },
        ManaSpendRiderKind::GrantRiot => PlayerManaSpendRiderKind::GrantRiot,
        ManaSpendRiderKind::EntryPlusOneCounters { amount } => {
            PlayerManaSpendRiderKind::EntryPlusOneCounters { amount }
        }
        ManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn => {
            PlayerManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn
        }
        ManaSpendRiderKind::CastDraw { amount } => PlayerManaSpendRiderKind::CastDraw { amount },
        ManaSpendRiderKind::CastGainLife { amount } => {
            PlayerManaSpendRiderKind::CastGainLife { amount }
        }
        ManaSpendRiderKind::CastScry { amount } => PlayerManaSpendRiderKind::CastScry { amount },
        ManaSpendRiderKind::CastCopySpell => PlayerManaSpendRiderKind::CastCopySpell,
        ManaSpendRiderKind::ExileOnResolveLinked { .. } => {
            PlayerManaSpendRiderKind::ExileOnResolveLinked
        }
        ManaSpendRiderKind::CastCreateCreatureToken(_) => PlayerManaSpendRiderKind::CastCopySpell,
    };
    Ok(PlayerManaSpendRider {
        spell_clauses,
        kind,
    })
}

pub(super) fn project_mana_predicate(
    pred: &spellwake_engine::mana::ManaSpendPredicate,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: impl Fn(SeatId) -> Result<Uuid, NativeProjectionError>,
) -> Result<crate::player_wire::PlayerManaPredicate, NativeProjectionError> {
    use crate::player_wire::{
        PlayerAbilityManaClause, PlayerAbilitySpendKind, PlayerManaPredicate,
        PlayerManaSpecialAction,
    };
    use spellwake_engine::mana::{AbilitySpendKind, ManaSpecialAction};
    let spell_clauses = pred
        .spell_clauses
        .iter()
        .map(|c| project_spell_mana_clause(c, vocabulary))
        .collect::<Result<Vec<_>, NativeProjectionError>>()?;
    let ability_clauses = pred
        .ability_clauses
        .iter()
        .map(|c| {
            Ok(PlayerAbilityManaClause {
                source_card_type: c.source_card_type.map(project_card_type_to_wire),
                source_creature_type: c
                    .source_creature_type
                    .map(|k| {
                        let label = vocabulary
                            .label(k)
                            .ok_or(NativeProjectionError::MissingNativeValue)?;
                        PlayerCreatureTypeLabel::try_from(label.to_owned())
                            .map_err(|_| NativeProjectionError::InvalidSnapshot)
                    })
                    .transpose()?,
                source_colorless: c.source_colorless,
                kind: c.kind.map(|k| match k {
                    AbilitySpendKind::Equip => PlayerAbilitySpendKind::Equip,
                    AbilitySpendKind::PowerUp => PlayerAbilitySpendKind::PowerUp,
                    AbilitySpendKind::GainClassLevel => PlayerAbilitySpendKind::GainClassLevel,
                }),
            })
        })
        .collect::<Result<Vec<_>, NativeProjectionError>>()?;
    let special_actions = pred
        .special_actions
        .iter()
        .map(|a| match a {
            ManaSpecialAction::Foretell => PlayerManaSpecialAction::Foretell,
            ManaSpecialAction::TurnFaceUp => PlayerManaSpecialAction::TurnFaceUp,
            ManaSpecialAction::TurnCreatureFaceUp => PlayerManaSpecialAction::TurnCreatureFaceUp,
            ManaSpecialAction::PayMorphCost => PlayerManaSpecialAction::PayMorphCost,
            ManaSpecialAction::TurnManifestedFaceUp => {
                PlayerManaSpecialAction::TurnManifestedFaceUp
            }
            ManaSpecialAction::UnlockDoor => PlayerManaSpecialAction::UnlockDoor,
            ManaSpecialAction::CumulativeUpkeep => PlayerManaSpecialAction::CumulativeUpkeep,
            ManaSpecialAction::TemporaryInstantAction => {
                PlayerManaSpecialAction::TemporaryInstantAction
            }
        })
        .collect();
    let spend_rider = pred
        .spend_rider
        .as_ref()
        .map(|rider| project_mana_spend_rider(rider, vocabulary, &resolve_seat))
        .transpose()?;
    Ok(PlayerManaPredicate {
        allow_any_spell: pred.allow_any_spell,
        spell_clauses,
        allow_any_ability: pred.allow_any_ability,
        ability_clauses,
        special_actions,
        makes_spell_uncounterable: pred.makes_spell_uncounterable,
        disallow_generic: pred.disallow_generic,
        allow_cost_containing_colorless: pred.allow_cost_containing_colorless,
        allow_cost_containing_x: pred.allow_cost_containing_x,
        spend_rider,
    })
}

fn ability_stable_key(game_id: Uuid, viewer: Uuid, reference: NativeReference) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"spellwake-ability-key-v1");
    hasher.update(game_id.as_bytes());
    hasher.update(viewer.as_bytes());
    match reference {
        NativeReference::ManaAbility { source, ability } => {
            hasher.update(b"mana:");
            hasher.update(format!("{source:?}:{ability:?}").as_bytes());
        }
        NativeReference::ActivatedAbility { source, ability } => {
            hasher.update(b"activated:");
            hasher.update(format!("{source:?}:{ability:?}").as_bytes());
        }
        NativeReference::TriggeredAbility { source, ability } => {
            hasher.update(b"triggered:");
            hasher.update(format!("{source:?}:{ability:?}").as_bytes());
        }
        NativeReference::ContinuousAbility { source, ability } => {
            hasher.update(b"continuous:");
            hasher.update(format!("{source:?}:{ability:?}").as_bytes());
        }
        NativeReference::GrantedAbility { source, effect } => {
            hasher.update(b"granted:");
            hasher.update(format!("{source:?}:{effect:?}").as_bytes());
        }
        _ => {
            hasher.update(b"other");
        }
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(19);
    hex.push_str("ab.");
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod counter_tests {
    use super::projected_player_counters;
    use spellwake_engine::effects::{CounterKind, CustomCounterKey};

    #[test]
    fn projected_player_counters_keep_named_counts_distinct_and_poison_separate() {
        let custom = |name| CounterKind::Custom(CustomCounterKey::from_label(name).unwrap());
        let amounts = [
            1.into(),
            2.into(),
            3.into(),
            4.into(),
            5.into(),
            6.into(),
            7.into(),
        ];
        let kinds = [
            CounterKind::Poison,
            CounterKind::Experience,
            CounterKind::Energy,
            CounterKind::Rad,
            CounterKind::Acorn,
            custom("ticket"),
            custom("rad"),
        ];
        let rows = projected_player_counters(kinds.into_iter().zip(&amounts)).unwrap();
        let names = rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "experience",
                "energy",
                "rad",
                "acorn",
                "ticket",
                "Custom (rad)"
            ]
        );
        for (row, expected) in rows.iter().zip(&amounts[1..]) {
            assert_eq!(row.count.as_rules_integer(), expected);
        }
    }
}
