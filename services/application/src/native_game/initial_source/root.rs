//! Closed per-game original setup. Reference authority comes from the caller.
use super::selected::SelectedRoot;
use super::*;
use crate::native_game::preparation_source::NativeReservedGameSource;
use spellwake_card_programs::commander::prepare_deck;
use spellwake_engine::characteristics::Color;
use spellwake_engine::{
    combat::CombatRules,
    effects::SeedCard,
    game::{GameId, OpeningSetup},
    object_identity::{CardId, ObjectDestination},
    setup::{GameSeed, StartingLife},
    shuffle::EntropyTape,
    variants::{EmperorState, KingdomsState, TableVariant, TeamId},
};
use std::collections::BTreeMap;

const COMMANDER_ROOT: &str = "native-initial-commander-v3";
const CONSTRUCTED_CUSTOM_ROOT: &str = "native-initial-v4";
const COMMANDER_CUSTOM_ROOT: &str = "native-initial-commander-v4";
const PLAYTEST_CUSTOM_ROOT: &str = "native-initial-playtest-v1";
const MAX_ROOT_BYTES: usize = 1_048_576;
const MAX_ENTROPY_WORDS: usize = 65_536;

type SeatSelectionIndices = Vec<Vec<(bool, usize)>>;
/// Mid-game turn/step boundary for custom card playtest roots.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeScheduledStart {
    pub turn: u32,
    pub step: NativeScheduledStep,
}
/// Supported starting step for mid-game playtest roots.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeScheduledStep {
    PrecombatMain,
}
/// Mid-game permanent counter & battle protector seed for `native-initial-playtest-v1`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeScheduledPermanentSeed {
    pub seat_index: usize,
    pub card_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defense: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plus_one_counters: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle_protector_seat_id: Option<Uuid>,
}
/// One original prepared zone, never an arbitrary saved continuation.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum NativeInitialZone {
    /// Declared top-to-bottom pre-shuffle library, inserted forward at LibraryBottom.
    Library,
    /// Prepared command-zone card; no Commander/companion qualification implied.
    Command,
    /// Sideboard / wishboard card seeded outside the game (CR 400.11).
    OutsideTheGame,
    /// Mid-game playtest hand card (`native-initial-playtest-v1` only).
    Hand,
    /// Mid-game playtest battlefield permanent controlled by owner (`native-initial-playtest-v1` only).
    Battlefield,
    /// Mid-game playtest graveyard card (`native-initial-playtest-v1` only).
    Graveyard,
    /// Mid-game playtest face-up exiled card (`native-initial-playtest-v1` only).
    Exile,
}
impl TryFrom<String> for NativeInitialZone {
    type Error = NativeInitialError;
    fn try_from(v: String) -> Result<Self, Self::Error> {
        match v.as_str() {
            "library" => Ok(Self::Library),
            "command" => Ok(Self::Command),
            "outside-the-game" => Ok(Self::OutsideTheGame),
            "hand" => Ok(Self::Hand),
            "battlefield" => Ok(Self::Battlefield),
            "graveyard" => Ok(Self::Graveyard),
            "exile" => Ok(Self::Exile),
            _ => Err(NativeInitialError::Invalid),
        }
    }
}
impl From<NativeInitialZone> for String {
    fn from(v: NativeInitialZone) -> Self {
        match v {
            NativeInitialZone::Library => "library",
            NativeInitialZone::Command => "command",
            NativeInitialZone::OutsideTheGame => "outside-the-game",
            NativeInitialZone::Hand => "hand",
            NativeInitialZone::Battlefield => "battlefield",
            NativeInitialZone::Graveyard => "graveyard",
            NativeInitialZone::Exile => "exile",
        }
        .into()
    }
}
/// One exact source-card occurrence. Repetition does not share a native CardId.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeInitialCard {
    pub oracle_id: OracleId,
    pub zone: NativeInitialZone,
}
/// Exact accepted seat input. This shape does not prove ownership or deck legality.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeInitialParticipant {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub life: RulesInteger,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub cards: Vec<NativeInitialCard>,
}
/// Original prepared setup selected by a trusted admission producer.
/// Never accept this as a player-owned Program/roster/entropy authority.
pub struct NativeInitialSpec {
    pub first_player_seat_id: Uuid,
    pub participants: Vec<NativeInitialParticipant>,
    pub entropy: Vec<NativeRevision>,
    pub playing_for_ante: bool,
}
/// Original application identity selected by accepted database source.
#[derive(Clone, Copy)]
pub struct NativeInitialIds {
    pub game_id: Uuid,
    pub context_id: Uuid,
    pub release_id: Uuid,
    pub profile_id: Uuid,
}
fn valid_ids(ids: NativeInitialIds) -> bool {
    [ids.game_id, ids.context_id, ids.release_id, ids.profile_id]
        .iter()
        .all(|id| !id.is_nil())
}
fn valid_roster(roster: &[Uuid]) -> bool {
    (2..=6).contains(&roster.len())
        && roster.iter().all(|id| !id.is_nil())
        && roster.iter().copied().collect::<BTreeSet<_>>().len() == roster.len()
}
/// Independently authorized exact initial artifact and accepted original tuple.
/// Construction checks consistency, never creates database/source authority.
pub struct NativeInitialExpected {
    reference: NativeArtifactRef,
    ids: NativeInitialIds,
    roster: Vec<Uuid>,
}
impl NativeInitialExpected {
    /// Bind the exact ref selected by accepted database/source, never player input.
    /// # Errors
    /// Rejects wrong artifact role/size, nil identities and invalid ordered roster.
    pub fn new(
        reference: NativeArtifactRef,
        release_id: Uuid,
        profile_id: Uuid,
        roster: Vec<Uuid>,
    ) -> Result<Self, NativeInitialError> {
        let ids = NativeInitialIds {
            game_id: reference.game_id(),
            context_id: reference.context_id(),
            release_id,
            profile_id,
        };
        if reference.role() != NativeArtifactRole::Initial
            || reference.size()
                > u64::try_from(MAX_ROOT_BYTES).map_err(|_| NativeInitialError::Size)?
            || !valid_ids(ids)
            || !valid_roster(&roster)
        {
            return Err(NativeInitialError::Invalid);
        }
        Ok(Self {
            reference,
            ids,
            roster,
        })
    }
    /// Exact independently selected original ref, still not a public/signed URL.
    pub fn reference(&self) -> &NativeArtifactRef {
        &self.reference
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Root {
    version: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    context_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    release_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    profile_id: Uuid,
    program_source_id: EvidenceHash,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    first_player_seat_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    participants: Vec<NativeInitialParticipant>,
    entropy: Vec<NativeRevision>,
    /// Only the private root stores this versioned continuation. Absence
    /// preserves finite-tape reconstruction of older games byte for byte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entropy_reserve_v1: Option<[u8; 32]>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "selected_object"
    )]
    selected: Option<SelectedRoot>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    match_custom_card_rules_snapshot: Vec<FrozenCustomCardRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    table_variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command_zone_format: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    planechase_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range_of_influence: Option<u8>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    seat_teams: BTreeMap<Uuid, u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    designated_emperors: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    playing_for_ante: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scheduled_start: Option<NativeScheduledStart>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    scheduled_permanents: Vec<NativeScheduledPermanentSeed>,
}
fn selected_object<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<SelectedRoot>, D::Error> {
    // Present null is invalid; only actual absence is the historical v1 default.
    crate::provider_json::object(d).map(Some)
}
struct Initialized {
    candidate: NativeCandidate,
    roster: Vec<NativeSeatBinding>,
    provenance: Option<Arc<NativeInitialProvenance>>,
}
impl Root {
    fn ids(&self) -> NativeInitialIds {
        NativeInitialIds {
            game_id: self.game_id,
            context_id: self.context_id,
            release_id: self.release_id,
            profile_id: self.profile_id,
        }
    }
    fn roster(&self) -> Vec<Uuid> {
        self.participants.iter().map(|p| p.seat_id).collect()
    }
    fn is_commander(&self) -> bool {
        matches!(
            self.version.as_str(),
            COMMANDER_ROOT | COMMANDER_CUSTOM_ROOT
        )
    }
    fn command_zone_rules(&self) -> Option<spellwake_engine::game::CommandZoneRules> {
        if self.is_commander() {
            Some(spellwake_engine::game::CommandZoneRules::commander())
        } else {
            self.command_zone_format
                .as_deref()
                .and_then(spellwake_engine::game::CommandZoneRules::for_format_key)
        }
    }
    fn validate(&self, source: &NativeProgramSource) -> Result<(), NativeInitialError> {
        let roster = self.roster();
        let has_custom_snapshot = !self.match_custom_card_rules_snapshot.is_empty();
        let is_playtest = self.version == PLAYTEST_CUSTOM_ROOT;
        let has_midgame_zone = self.participants.iter().any(|p| {
            p.cards.iter().any(|c| {
                matches!(
                    c.zone,
                    NativeInitialZone::Hand
                        | NativeInitialZone::Battlefield
                        | NativeInitialZone::Graveyard
                        | NativeInitialZone::Exile
                )
            })
        });
        let has_scheduled_permanents = !self.scheduled_permanents.is_empty();
        if !matches!(
            (
                self.version.as_str(),
                self.selected.is_some(),
                has_custom_snapshot,
                self.scheduled_start.is_some()
            ),
            ("native-initial-v1", false, false, false)
                | ("native-initial-v2" | COMMANDER_ROOT, true, false, false)
                | (
                    CONSTRUCTED_CUSTOM_ROOT | COMMANDER_CUSTOM_ROOT,
                    true,
                    true,
                    false
                )
                | (PLAYTEST_CUSTOM_ROOT, true, true, true)
        ) || (!is_playtest && (has_midgame_zone || has_scheduled_permanents))
            || (is_playtest
                && (roster.len() != 2
                    || self
                        .scheduled_start
                        .is_none_or(|s| s.turn == 0 || s.turn > 50)))
            || !valid_ids(self.ids())
            || !valid_roster(&roster)
            || !roster.contains(&self.first_player_seat_id)
            || (self.entropy_reserve_v1.is_some() && self.selected.is_none())
            || self.entropy.is_empty()
            || self.entropy.len() > MAX_ENTROPY_WORDS
            || self.participants.iter().any(|p| {
                !p.life.is_positive() || p.cards.len() > crate::player_wire::MAX_PLAYER_ITEMS
            })
        {
            return Err(NativeInitialError::Invalid);
        }
        if self.is_commander() && !(2..=6).contains(&roster.len()) {
            return Err(NativeInitialError::Invalid);
        }
        if self.command_zone_format.is_some() && self.command_zone_rules().is_none() {
            return Err(NativeInitialError::Invalid);
        }
        let variant = self
            .table_variant
            .as_deref()
            .map_or(TableVariant::StandardFfa, TableVariant::from_profile_key);
        if (variant != TableVariant::Emperor && !self.designated_emperors.is_empty())
            || (!variant.is_team_based() && !self.seat_teams.is_empty())
        {
            return Err(NativeInitialError::Invalid);
        }
        if !self.seat_teams.is_empty() {
            let distinct_teams: BTreeSet<u8> = self.seat_teams.values().copied().collect();
            if self.seat_teams.len() != roster.len()
                || !roster.iter().all(|id| self.seat_teams.contains_key(id))
                || distinct_teams.len() < 2
            {
                return Err(NativeInitialError::Invalid);
            }
        } else if variant.uses_shared_team_turns() {
            return Err(NativeInitialError::Invalid);
        }
        if &self.program_source_id != source.identity() {
            return Err(NativeInitialError::ForeignSource);
        }
        self.selected_indices()?;
        Ok(())
    }
    fn selected_indices(&self) -> Result<Option<SeatSelectionIndices>, NativeInitialError> {
        self.selected
            .as_ref()
            .map(|selected| {
                if self.is_commander() {
                    selected.validate_commander(self.ids(), &self.participants)
                } else {
                    selected.validate(self.ids(), &self.participants)
                }
            })
            .transpose()
    }

    fn commander_identities(
        &self,
        source: &NativeProgramSource,
        overlay: Option<&NativeProgramOverlay>,
        roster: &[NativeSeatBinding],
    ) -> Result<BTreeMap<SeatId, BTreeSet<Color>>, NativeInitialError> {
        let inventory = source
            .commander_inventory
            .as_ref()
            .ok_or(NativeInitialError::ForeignSource)?;
        self.participants
            .iter()
            .zip(roster)
            .map(|(participant, seat)| {
                let mut commanders = Vec::new();
                let mut library = Vec::new();
                let mut custom_commander_ci = BTreeSet::new();
                let mut custom_library_ci = Vec::new();
                for card in &participant.cards {
                    if let Some(ci) = overlay.and_then(|ov| ov.color_identity(&card.oracle_id)) {
                        match card.zone {
                            NativeInitialZone::Command => {
                                custom_commander_ci.extend(ci.iter().copied())
                            }
                            NativeInitialZone::Library => custom_library_ci.push(ci),
                            NativeInitialZone::OutsideTheGame
                            | NativeInitialZone::Hand
                            | NativeInitialZone::Battlefield
                            | NativeInitialZone::Graveyard
                            | NativeInitialZone::Exile => {}
                        }
                        continue;
                    }
                    match card.zone {
                        NativeInitialZone::Library => library.push(card.oracle_id.clone()),
                        NativeInitialZone::Command => commanders.push(card.oracle_id.clone()),
                        NativeInitialZone::OutsideTheGame
                        | NativeInitialZone::Hand
                        | NativeInitialZone::Battlefield
                        | NativeInitialZone::Graveyard
                        | NativeInitialZone::Exile => {}
                    }
                }
                if self.is_commander()
                    && custom_commander_ci.is_empty()
                    && custom_library_ci.is_empty()
                {
                    let deck = prepare_deck(
                        inventory,
                        &source.names,
                        &commanders,
                        &library,
                        &BTreeMap::new(),
                    )
                    .map_err(|_| NativeInitialError::ForeignSource)?;
                    Ok((seat.native_seat, deck.color_identity().clone()))
                } else {
                    let mut identity = custom_commander_ci;
                    for cmd in &commanders {
                        if let Some(ci) = inventory.source_color_identity(cmd.as_str()) {
                            for s in ci {
                                match s.as_str() {
                                    "W" => {
                                        identity.insert(Color::White);
                                    }
                                    "U" => {
                                        identity.insert(Color::Blue);
                                    }
                                    "B" => {
                                        identity.insert(Color::Black);
                                    }
                                    "R" => {
                                        identity.insert(Color::Red);
                                    }
                                    "G" => {
                                        identity.insert(Color::Green);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    for lib_card in &library {
                        let Some(ci) = inventory.source_color_identity(lib_card.as_str()) else {
                            return Err(NativeInitialError::ForeignSource);
                        };
                        for s in ci {
                            let color = match s.as_str() {
                                "W" => Some(Color::White),
                                "U" => Some(Color::Blue),
                                "B" => Some(Color::Black),
                                "R" => Some(Color::Red),
                                "G" => Some(Color::Green),
                                _ => None,
                            };
                            if color.is_some_and(|c| !identity.contains(&c)) {
                                return Err(NativeInitialError::ForeignSource);
                            }
                        }
                    }
                    for ci in custom_library_ci {
                        if !ci.is_subset(&identity) {
                            return Err(NativeInitialError::ForeignSource);
                        }
                    }
                    Ok((seat.native_seat, identity))
                }
            })
            .collect()
    }

    fn initialize(self, source: &NativeProgramSource) -> Result<Initialized, NativeInitialError> {
        self.validate(source)?;
        let indices = self.selected_indices()?;
        let overlay = if self.match_custom_card_rules_snapshot.is_empty() {
            None
        } else {
            Some(Arc::new(NativeProgramOverlay::compile(
                &self.match_custom_card_rules_snapshot,
                &source.vocabulary,
            )?))
        };
        let mut physical = BTreeMap::new();
        let mut printings = BTreeMap::new();
        let mut slot_card_ids: BTreeMap<(usize, usize), CardId> = BTreeMap::new();
        let mut cards: Vec<SeedCard> = Vec::new();
        let mut roster = Vec::new();
        let mut life = Vec::new();
        let mut next_card = 1_u64;
        let mut active = None;
        for (index, participant) in self.participants.iter().enumerate() {
            let native_seat =
                SeatId(u32::try_from(index).map_err(|_| NativeInitialError::Invalid)?);
            if participant.seat_id == self.first_player_seat_id {
                active = Some(native_seat);
            }
            roster.push(NativeSeatBinding {
                seat_id: participant.seat_id,
                native_seat,
            });
            life.push(StartingLife {
                player: native_seat,
                total: participant.life.clone(),
            });
            for (card_index, card) in participant.cards.iter().enumerate() {
                let destination = match card.zone {
                    NativeInitialZone::Library => ObjectDestination::LibraryBottom,
                    NativeInitialZone::Command => ObjectDestination::Command,
                    NativeInitialZone::OutsideTheGame => ObjectDestination::OutsideTheGame,
                    NativeInitialZone::Hand => ObjectDestination::Hand,
                    NativeInitialZone::Battlefield => ObjectDestination::Battlefield {
                        controller: native_seat,
                    },
                    NativeInitialZone::Graveyard => ObjectDestination::Graveyard,
                    NativeInitialZone::Exile => ObjectDestination::Exile,
                };
                let seeded = if let Some(custom_seed) = overlay.as_deref().and_then(|ov| {
                    ov.seed(&card.oracle_id, CardId(next_card), native_seat, destination)
                }) {
                    custom_seed
                } else {
                    source.registry.seed(
                        &card.oracle_id,
                        CardId(next_card),
                        native_seat,
                        destination,
                    )?
                };
                cards.push(seeded);
                slot_card_ids.insert((index, card_index), CardId(next_card));
                if let Some(indices) = &indices {
                    let (is_custom, entry_idx) = indices[index][card_index];
                    physical.insert(CardId(next_card), (index, is_custom, entry_idx));
                    if !is_custom
                        && let Some(printing) = self
                            .selected
                            .as_ref()
                            .and_then(|selected| selected.physical_printing(index, entry_idx))
                    {
                        printings.insert(CardId(next_card), printing);
                    }
                }
                next_card = next_card
                    .checked_add(1)
                    .ok_or(NativeInitialError::Invalid)?;
            }
        }
        let table_variant = self
            .table_variant
            .as_deref()
            .map_or(TableVariant::StandardFfa, TableVariant::from_profile_key);
        let mut native_seats: Vec<SeatId> = roster.iter().map(|s| s.native_seat).collect();
        let mut seat_teams: BTreeMap<SeatId, TeamId> = BTreeMap::new();
        for binding in &roster {
            if let Some(&team_idx) = self.seat_teams.get(&binding.seat_id) {
                seat_teams.insert(binding.native_seat, TeamId(team_idx));
            }
        }
        if table_variant == TableVariant::Archenemy {
            if native_seats.len() != 4
                || seat_teams
                    .values()
                    .filter(|team| **team == TeamId(0))
                    .count()
                    != 1
                || seat_teams
                    .values()
                    .filter(|team| **team == TeamId(1))
                    .count()
                    != 3
            {
                return Err(NativeInitialError::Invalid);
            }
            active = native_seats
                .iter()
                .copied()
                .find(|seat| seat_teams.get(seat) == Some(&TeamId(0)));
            if !self.is_commander() {
                for entry in &mut life {
                    entry.total = if Some(entry.player) == active {
                        40.into()
                    } else {
                        20.into()
                    };
                }
            }
        }
        if table_variant.is_open_team_game() {
            if seat_teams.values().any(|team| team.0 >= 6) {
                return Err(NativeInitialError::Invalid);
            }
            native_seats = table_variant
                .team_play_order(&native_seats, &seat_teams)
                .map_err(|_| NativeInitialError::Invalid)?;
        }
        let emperor = if table_variant == TableVariant::Emperor {
            // Keep reservation indexes stable for physical cards and replay. Only
            // the circular playing order changes when the host names emperors.
            let designated = self
                .designated_emperors
                .iter()
                .map(|id| {
                    roster
                        .iter()
                        .find(|binding| binding.seat_id == *id)
                        .map(|binding| binding.native_seat)
                        .ok_or(NativeInitialError::Invalid)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let emp = EmperorState::from_lineup(&native_seats, &seat_teams, &designated)
                .map_err(|_| NativeInitialError::Invalid)?;
            native_seats = emp.play_order();
            seat_teams = emp.seat_teams();
            // A uniform draw over six seats also picks each emperor with equal odds.
            active = emp
                .teams()
                .iter()
                .find(|team| {
                    active.is_some_and(|seat| seat_teams.get(&seat) == Some(&team.team_id))
                })
                .map(|team| team.emperor);
            Some(emp)
        } else {
            None
        };
        let mut entropy = self.entropy.iter().map(|word| word.get());
        let kingdoms = if table_variant == TableVariant::Kingdoms {
            let entropy_seed = entropy.next().ok_or(NativeInitialError::Invalid)?;
            let k = KingdomsState::assign_deterministic(&native_seats, entropy_seed)
                .map_err(|_| NativeInitialError::Invalid)?;
            for entry in &mut life {
                entry.total = k.starting_life_for(entry.player, entry.total.clone());
            }
            Some(k)
        } else {
            None
        };
        let initial_battlefield_order = cards
            .iter()
            .filter(|card| matches!(card.destination, ObjectDestination::Battlefield { .. }))
            .map(|card| card.card)
            .collect();
        let mut setup = OpeningSetup {
            seed: GameSeed {
                seats: native_seats,
                active: active.ok_or(NativeInitialError::Invalid)?,
                combat_rules: CombatRules::UnrestrictedFreeForAll,
                cards,
                initial_battlefield_order,
                initial_world_cohorts: vec![],
                mana: vec![],
                life,
                creature_vocabulary: Arc::clone(&source.vocabulary),
                name_rules: Arc::clone(&source.names),
                table_variant,
                seat_teams,
                range_of_influence: self.range_of_influence,
                planechase: None,
                archenemy: None,
                emperor,
                kingdoms,
            },
            entropy: EntropyTape::new(entropy.collect()),
        };
        if table_variant == TableVariant::Archenemy {
            let count = if self
                .command_zone_rules()
                .is_some_and(|rules| rules.starting_life >= 30)
            {
                10
            } else {
                20
            };
            install_scheme_deck(source, &mut setup, next_card, count)?;
            next_card = next_card
                .checked_add(count)
                .ok_or(NativeInitialError::Invalid)?;
        }
        if self.planechase_enabled {
            install_planar_deck(source, &mut setup, next_card)?;
        }
        let game = GameId(self.game_id.as_u128());
        let context = source.context(self.release_id, self.profile_id)?;
        let mut candidate = if let Some(scheduled) = self.scheduled_start {
            let start = spellwake_engine::turn::TurnStart {
                number: u64::from(scheduled.turn),
                step: match scheduled.step {
                    NativeScheduledStep::PrecombatMain => {
                        spellwake_engine::turn::Step::PrecombatMain
                    }
                },
            };
            let seat_ids = setup.seed.seats.clone();
            let playtest_entropy = setup.entropy;
            let permanent_seeds = self
                .scheduled_permanents
                .iter()
                .map(|perm| {
                    let card_id = slot_card_ids
                        .get(&(perm.seat_index, perm.card_index))
                        .copied()
                        .ok_or(NativeInitialError::Invalid)?;
                    let protector = perm
                        .battle_protector_seat_id
                        .map(|seat_uuid| {
                            roster
                                .iter()
                                .find(|b| b.seat_id == seat_uuid)
                                .map(|b| b.native_seat)
                                .ok_or(NativeInitialError::Invalid)
                        })
                        .transpose()?;
                    Ok((
                        card_id,
                        perm.loyalty,
                        perm.defense,
                        perm.plus_one_counters,
                        protector,
                    ))
                })
                .collect::<Result<Vec<_>, NativeInitialError>>()?;
            GameState::initialize_scheduled_with_setup(game, context, setup.seed, start, |state| {
                state.seed_entropy(playtest_entropy);
                for (card_id, loyalty, defense, plus_one, protector) in permanent_seeds {
                    let obj = state
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .find(|o| o.card_id() == Some(card_id))
                        .map(|o| o.id())
                        .ok_or(spellwake_engine::game::GameError::Effect(
                            spellwake_engine::effects::EffectError::InvalidSetup,
                        ))?;
                    if let Some(n) = loyalty
                        && n > 0
                    {
                        state.seed_permanent_counter(
                            obj,
                            spellwake_engine::effects::CounterKind::Loyalty,
                            i64::from(n).into(),
                        )?;
                    }
                    if let Some(n) = defense
                        && n > 0
                    {
                        state.seed_permanent_counter(
                            obj,
                            spellwake_engine::effects::CounterKind::Defense,
                            i64::from(n).into(),
                        )?;
                    }
                    if let Some(n) = plus_one
                        && n > 0
                    {
                        state.seed_permanent_counter(
                            obj,
                            spellwake_engine::effects::CounterKind::PlusOne,
                            i64::from(n).into(),
                        )?;
                    }
                    if let Some(prot) = protector {
                        state.seed_battle_protector(obj, prot)?;
                    }
                }
                for seat in seat_ids {
                    state.seed_turn_start_control(seat)?;
                }
                Ok(())
            })
        } else if let Some(rules) = self.command_zone_rules() {
            let identities = self.commander_identities(source, overlay.as_deref(), &roster)?;
            GameState::initialize_command_zone_opening_with_identities(
                game, context, setup, identities, rules,
            )
        } else {
            GameState::initialize_opening(game, context, setup)
        }
        .map_err(|error| NativeInitialError::Native(Box::new(error)))?;
        if let Some(seed) = self.entropy_reserve_v1 {
            candidate
                .seed_entropy_reserve(seed)
                .map_err(|error| NativeInitialError::Native(Box::new(error)))?;
        }
        if !printings.is_empty() {
            candidate
                .seed_physical_printings(printings)
                .map_err(|error| NativeInitialError::Native(Box::new(error)))?;
        }
        candidate.set_card_name_vocabulary(Arc::clone(&source.card_names));
        candidate.set_conjure_catalog(source.conjure_catalog());
        if let Some(ov) = overlay.as_deref() {
            for program in ov.programs() {
                candidate
                    .register_conjure_program(program.clone())
                    .map_err(|_| NativeInitialError::Invalid)?;
            }
        }
        if self.playing_for_ante {
            candidate.set_playing_for_ante(true);
        }
        let ids = self.ids();
        Ok(Initialized {
            candidate,
            roster,
            provenance: self
                .selected
                .map(|selected| Arc::new(selected.bind(ids, physical, overlay))),
        })
    }
}
/// Select without replacement from the pinned, compiled scheme catalogue.
/// Only the public reveals leave the native state. Replay consumes the same tape.
fn scheme_pool(
    source: &NativeProgramSource,
) -> Vec<(&OracleId, &spellwake_content::InventoryCard)> {
    use spellwake_engine::program::{CardType, Supertype, TriggerEvent};
    let mut pool = Vec::new();
    let mut seen = BTreeSet::new();
    for (oracle, card) in &source.catalogue {
        if card.layout != "scheme" {
            continue;
        }
        let Some(binding) = source.registry.resolve(oracle) else {
            continue;
        };
        let program = binding.program();
        if program.has_type(CardType::Scheme)
            && (program.supertypes.contains(&Supertype::Ongoing)
                || program
                    .triggered
                    .iter()
                    .any(|t| matches!(&*t.condition.event, TriggerEvent::SchemeSetInMotion)))
            && seen.insert(&card.name)
        {
            pool.push((oracle, card));
        }
    }
    pool
}

fn install_scheme_deck(
    source: &NativeProgramSource,
    setup: &mut OpeningSetup,
    first_card: u64,
    count: u64,
) -> Result<(), NativeInitialError> {
    let mut pool = scheme_pool(source);
    if pool.len() < usize::try_from(count).map_err(|_| NativeInitialError::Invalid)? {
        return Err(NativeInitialError::Invalid);
    }
    let mut deck = Vec::new();
    for slot in 0..count {
        let (index, remaining, _) = setup
            .entropy
            .uniform_index_recorded(pool.len())
            .map_err(|_| NativeInitialError::Invalid)?;
        setup.entropy = remaining;
        let (oracle, card) = pool.swap_remove(index);
        let id = first_card
            .checked_add(slot)
            .ok_or(NativeInitialError::Invalid)?;
        let scheme = source.registry.seed(
            oracle,
            CardId(id),
            setup.seed.active,
            ObjectDestination::Command,
        )?;
        deck.push((scheme, card.name.clone()));
    }
    setup
        .seed
        .install_scheme_deck(deck)
        .map_err(|_| NativeInitialError::Invalid)?;
    setup
        .seed
        .archenemy
        .as_mut()
        .ok_or(NativeInitialError::Invalid)?
        .set_shared_life(count == 10);
    Ok(())
}

/// Rebuild the shared planar deck from the pinned catalogue and recorded entropy.
/// These cards never consume a player's collection entries.
fn install_planar_deck(
    source: &NativeProgramSource,
    setup: &mut OpeningSetup,
    mut next_card: u64,
) -> Result<(), NativeInitialError> {
    use spellwake_engine::program::CardType;
    let mut planes = Vec::new();
    let mut phenomena = Vec::new();
    for (oracle, card) in &source.catalogue {
        if card.layout != "planar" {
            continue;
        }
        let binding = source
            .registry
            .resolve(oracle)
            .ok_or(NativeInitialError::Invalid)?;
        if binding.program().has_type(CardType::Plane) {
            planes.push((oracle, card));
        } else if binding.program().has_type(CardType::Phenomenon) {
            phenomena.push((oracle, card));
        }
    }
    let count = (setup.seed.seats.len() * 10).max(40);
    let mut encounters = (count / 10).min(phenomena.len());
    if planes.len() < count - encounters {
        return Err(NativeInitialError::Invalid);
    }
    let mut deck = Vec::with_capacity(count);
    for slot in 0..count {
        // The opening card is always a plane. Interleave phenomena uniformly
        // without replacement among the remaining slots.
        let encounter = if slot > 0 && encounters > 0 {
            let (index, remaining, _) = setup
                .entropy
                .uniform_index_recorded(count - slot)
                .map_err(|_| NativeInitialError::Invalid)?;
            setup.entropy = remaining;
            index < encounters
        } else {
            false
        };
        let pool = if encounter {
            encounters -= 1;
            &mut phenomena
        } else {
            &mut planes
        };
        let (index, remaining, _) = setup
            .entropy
            .uniform_index_recorded(pool.len())
            .map_err(|_| NativeInitialError::Invalid)?;
        setup.entropy = remaining;
        let (oracle, card) = pool.swap_remove(index);
        let plane = source.registry.seed(
            oracle,
            CardId(next_card),
            setup.seed.active,
            ObjectDestination::Command,
        )?;
        next_card = next_card
            .checked_add(1)
            .ok_or(NativeInitialError::Invalid)?;
        deck.push((plane, card.name.clone()));
    }
    setup
        .seed
        .install_planar_deck(deck)
        .map_err(|_| NativeInitialError::Invalid)
}

/// Exact original root plus actual uninstalled opening candidate and seat mapping.
/// No Debug, database acceptance, public admission or full-card qualification.
pub struct PreparedNativeOpening {
    bytes: Vec<u8>,
    reference: NativeArtifactRef,
    candidate: NativeCandidate,
    roster: Vec<NativeSeatBinding>,
    provenance: Option<Arc<NativeInitialProvenance>>,
}
impl PreparedNativeOpening {
    /// Bind the host's private reserve before retaining or publishing the
    /// opening. Both the immediate candidate and later reconstruction receive
    /// the same seed. Neither the seed nor opening material enters player input.
    pub(in crate::native_game) fn with_entropy_reserve(
        mut self,
        seeds: [Uuid; 2],
    ) -> Result<Self, NativeInitialError> {
        let mut root: Root =
            crate::decode_wire_object(&self.bytes).map_err(NativeInitialError::Json)?;
        if root.entropy_reserve_v1.is_some()
            || root.selected.is_none()
            || seeds.iter().any(Uuid::is_nil)
        {
            return Err(NativeInitialError::Invalid);
        }
        let seed: [u8; 32] = Sha256::new()
            .chain_update(b"spellwake-native-entropy-reserve-v1")
            .chain_update(root.game_id.as_bytes())
            .chain_update(root.context_id.as_bytes())
            .chain_update(seeds[0].as_bytes())
            .chain_update(seeds[1].as_bytes())
            .finalize()
            .into();
        self.candidate
            .seed_entropy_reserve(seed)
            .map_err(|error| NativeInitialError::Native(Box::new(error)))?;
        root.entropy_reserve_v1 = Some(seed);
        self.bytes = serde_json::to_vec(&root).map_err(NativeInitialError::Json)?;
        if self.bytes.len() > MAX_ROOT_BYTES {
            return Err(NativeInitialError::Size);
        }
        self.reference = NativeArtifactRef::for_bytes(
            root.game_id,
            root.context_id,
            NativeArtifactRole::Initial,
            &self.bytes,
        )?;
        Ok(self)
    }

    /// Exact frozen selected origin mapping, absent for historical v1 roots.
    pub fn provenance(&self) -> Option<&NativeInitialProvenance> {
        self.provenance.as_deref()
    }
    pub(in crate::native_game) fn shared_provenance(&self) -> Option<Arc<NativeInitialProvenance>> {
        self.provenance.clone()
    }
    /// Original root bytes for private retention; entropy must stay confidential.
    pub fn original_bytes(&self) -> &[u8] {
        &self.bytes
    }
    /// Content-derived original ref; this getter does not prove retention/acceptance.
    pub fn reference(&self) -> &NativeArtifactRef {
        &self.reference
    }
    /// Actual native opening candidate; caller must durably accept before install.
    pub fn candidate(&self) -> &NativeCandidate {
        &self.candidate
    }
    /// Bind a caller-established participant to this exact uninstalled candidate.
    /// # Errors
    /// Rejects foreign viewer or inconsistent native/application basis/roster.
    pub fn binding(&self, viewer: Uuid) -> Result<NativeBinding, NativeInitialError> {
        Ok(NativeBinding::new(
            self.reference.context_id(),
            self.candidate.state().basis().clone(),
            self.roster.clone(),
            viewer,
        )?)
    }
    /// Transfer exact original bytes/ref/candidate/roster to durable acceptance owner.
    pub fn into_parts(
        self,
    ) -> (
        Vec<u8>,
        NativeArtifactRef,
        NativeCandidate,
        Vec<NativeSeatBinding>,
    ) {
        (self.bytes, self.reference, self.candidate, self.roster)
    }
}
/// Produce an original root and actual opening proposal from trusted prepared inputs.
/// No release/deck/collection source authority is established by this function.
/// # Errors
/// Rejects invalid source/setup/bounds and actual guarded/native initialization errors.
pub fn prepare_initial(
    ids: NativeInitialIds,
    source: &NativeProgramSource,
    spec: NativeInitialSpec,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    let root = Root {
        version: "native-initial-v1".into(),
        game_id: ids.game_id,
        context_id: ids.context_id,
        release_id: ids.release_id,
        profile_id: ids.profile_id,
        program_source_id: source.identity().clone(),
        first_player_seat_id: spec.first_player_seat_id,
        participants: spec.participants,
        entropy: spec.entropy,
        entropy_reserve_v1: None,
        selected: None,
        match_custom_card_rules_snapshot: Vec::new(),
        table_variant: None,
        command_zone_format: None,
        planechase_enabled: false,
        range_of_influence: None,
        seat_teams: BTreeMap::new(),
        designated_emperors: Vec::new(),
        playing_for_ante: spec.playing_for_ante,
        scheduled_start: None,
        scheduled_permanents: Vec::new(),
    };
    prepare_root(root, source)
}

fn collect_frozen_custom_cards(
    reservation: &NativeReservedGameSource,
    set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
) -> Vec<FrozenCustomCardRules> {
    let mut by_rev = BTreeMap::new();
    for seat in &reservation.metadata().seats {
        for ce in &seat.custom_entries {
            by_rev
                .entry(ce.custom_card_revision_id)
                .or_insert_with(|| FrozenCustomCardRules {
                    custom_card_revision_id: ce.custom_card_revision_id,
                    custom_card_id: ce.custom_card_id,
                    rules_sha256: ce.rules_sha256.clone(),
                    name: ce.name.clone(),
                    layout: ce.layout.clone(),
                    rarity: ce.rarity.clone(),
                    faces_rules: ce.faces_rules.clone(),
                    compiler_revision: ce.compiler_revision.clone(),
                    set_plugin: set_plugin.cloned(),
                });
        }
    }
    by_rev.into_values().collect()
}
/// Preserve a sealed reservation's selected entries and explicit physical assignments.
/// The admission policy still owns the complete setup, section/zone rules, life,
/// entropy, format and native qualification. This function does not grant admission.
/// # Errors
/// Rejects foreign seat/entry/Oracle, overconsumption, invalid scope/setup and original
/// byte bounds, in addition to actual guarded source/native initialization errors.
pub fn prepare_selected_initial(
    context_id: Uuid,
    source: &NativeProgramSource,
    reservation: &NativeReservedGameSource,
    spec: NativeInitialSpec,
    selection: Vec<NativeInitialSelection>,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    prepare_selected_initial_with_command_zone(
        context_id,
        source,
        reservation,
        spec,
        selection,
        None,
    )
}

pub(super) fn prepare_selected_initial_with_command_zone(
    context_id: Uuid,
    source: &NativeProgramSource,
    reservation: &NativeReservedGameSource,
    spec: NativeInitialSpec,
    selection: Vec<NativeInitialSelection>,
    command_zone_format: Option<String>,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    let r = reservation.metadata();
    let frozen_custom = collect_frozen_custom_cards(reservation, None);
    let version = if frozen_custom.is_empty() {
        "native-initial-v2"
    } else {
        CONSTRUCTED_CUSTOM_ROOT
    };
    let root = Root {
        version: version.into(),
        game_id: r.game_id,
        context_id,
        release_id: r.release.id,
        profile_id: r.profile.id,
        program_source_id: source.identity().clone(),
        first_player_seat_id: spec.first_player_seat_id,
        participants: spec.participants,
        entropy: spec.entropy,
        entropy_reserve_v1: None,
        selected: Some(SelectedRoot::from_reserved(reservation, selection)?),
        match_custom_card_rules_snapshot: frozen_custom,
        table_variant: (TableVariant::from_profile_key(&r.profile.key)
            != TableVariant::StandardFfa)
            .then(|| r.profile.key.clone()),
        command_zone_format,
        planechase_enabled: r.planechase_enabled,
        range_of_influence: r.range_of_influence,
        seat_teams: map_reserved_seat_teams(&r.seats, &r.profile.key),
        designated_emperors: r
            .seats
            .iter()
            .filter(|seat| seat.is_emperor)
            .map(|seat| seat.seat_id)
            .collect(),
        playing_for_ante: spec.playing_for_ante || r.playing_for_ante,
        scheduled_start: None,
        scheduled_permanents: Vec::new(),
    };
    prepare_root(root, source)
}

/// Construct a mid-game custom card playtest initial root entering directly at
/// Precombat Main Phase with cards already seeded across battlefield, hand, graveyard,
/// exile, and shuffled library.
///
/// # Errors
/// Rejects invalid reservation, custom card compilation failure, or native engine setup errors.
#[allow(clippy::too_many_arguments)]
pub fn prepare_playtest_initial(
    context_id: Uuid,
    source: &NativeProgramSource,
    reservation: &NativeReservedGameSource,
    spec: NativeInitialSpec,
    selection: Vec<NativeInitialSelection>,
    scheduled_start: NativeScheduledStart,
    scheduled_permanents: Vec<NativeScheduledPermanentSeed>,
    set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    let r = reservation.metadata();
    let frozen_custom = collect_frozen_custom_cards(reservation, set_plugin);
    if frozen_custom.is_empty() {
        return Err(NativeInitialError::Invalid);
    }
    let root = Root {
        version: PLAYTEST_CUSTOM_ROOT.into(),
        game_id: r.game_id,
        context_id,
        release_id: r.release.id,
        profile_id: r.profile.id,
        program_source_id: source.identity().clone(),
        first_player_seat_id: spec.first_player_seat_id,
        participants: spec.participants,
        entropy: spec.entropy,
        entropy_reserve_v1: None,
        selected: Some(SelectedRoot::from_reserved(reservation, selection)?),
        match_custom_card_rules_snapshot: frozen_custom,
        table_variant: None,
        command_zone_format: None,
        planechase_enabled: false,
        range_of_influence: None,
        seat_teams: BTreeMap::new(),
        designated_emperors: Vec::new(),
        playing_for_ante: false,
        scheduled_start: Some(scheduled_start),
        scheduled_permanents,
    };
    prepare_root(root, source)
}

fn map_reserved_seat_teams(
    seats: &[crate::native_game::preparation_source::NativeReservedSeat],
    profile: &str,
) -> BTreeMap<Uuid, u8> {
    let mut team_indices: BTreeMap<&str, u8> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for seat in seats {
        if let Some(team_ref) = &seat.team_ref {
            let next_id = u8::try_from(team_indices.len()).unwrap_or(u8::MAX);
            let idx = match team_ref.as_str() {
                "archenemy" if profile == "archenemy" => 0,
                "allies" if profile == "archenemy" => 1,
                _ if profile == "archenemy" => u8::MAX,
                key if matches!(profile, "teams" | "alternating_teams") => match key.as_bytes() {
                    [b't', b'e', b'a', b'm', b'_', letter @ b'a'..=b'f'] => letter - b'a',
                    _ => u8::MAX,
                },
                "team_a" if profile == "emperor" => 0,
                "team_b" if profile == "emperor" => 1,
                key => *team_indices.entry(key).or_insert(next_id),
            };
            out.insert(seat.seat_id, idx);
        }
    }
    out
}
/// Construct an exact Commander opening from an independently admitted reservation.
/// The worker supplies the server-selected starter and entropy. The root keeps
/// the original selected entry IDs and revalidates the same deck during replay.
///
/// # Errors
/// Rejects mismatched format, release, roster, sections, deck rules, or
/// unavailable executable definitions. This root covers two to six seats,
/// with color identities determined by the selected cards.
pub fn prepare_reserved_commander_opening(
    context_id: Uuid,
    source: &NativeProgramSource,
    reservation: &NativeReservedGameSource,
    format: &crate::account::FormatSummary,
    first_player_seat_id: Uuid,
    entropy: Vec<NativeRevision>,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    use num_traits::ToPrimitive;
    let r = reservation.metadata();
    let is_ranked_cedh = r.mode == crate::decks::PlayMode::Collection && r.competitive;
    let distinct_human_accounts = r
        .seats
        .iter()
        .filter(|s| s.controller_kind == crate::match_history::ControllerKind::Human)
        .filter_map(|s| s.account_id)
        .collect::<BTreeSet<_>>()
        .len();
    let mode_and_seats_ok = if is_ranked_cedh {
        CommanderRelease::is_ranked_cedh_profile(&r.profile)
            && r.seats.len() == 4
            && !r.allow_custom_cards
            && r.seats.iter().all(|s| {
                s.controller_kind == crate::match_history::ControllerKind::Human
                    && s.custom_entries.is_empty()
            })
            && distinct_human_accounts == 4
    } else {
        !CommanderRelease::is_ranked_cedh_profile(&r.profile)
            && !r.competitive
            && (r.mode == crate::decks::PlayMode::Open
                || (r.mode == crate::decks::PlayMode::Collection
                    && !r.allow_custom_cards
                    && r.seats.iter().all(|s| s.custom_entries.is_empty())))
            && (2..=6).contains(&r.seats.len())
    };
    if format.key != "commander"
        || format.id != r.format_id
        || !r.game_index.is_zero()
        || !mode_and_seats_ok
        || r.structure != crate::rooms::configuration::MatchStructure::Bo1
        || !r
            .admission_qualification_ref
            .as_str()
            .strip_prefix("native-constructed-ffa-candidate-v1/commander/sha256:")
            .is_some_and(crate::source_protocol::valid_digest)
        || r.release.program_manifest_ref.as_str() != source.identity().as_str()
        || r.release.kernel_ref.as_str() != format!("sha256:{}", native_runtime_identity())
        || r.release.rules_ref.as_str() != hash_text(source.vocabulary.rules_sha256()).as_str()
    {
        return Err(NativeInitialError::ForeignSource);
    }
    let team_based = TableVariant::from_profile_key(&r.profile.key).is_team_based();
    if is_ranked_cedh && team_based {
        return Err(NativeInitialError::ForeignSource);
    }
    let distinct_teams: BTreeSet<&str> = r
        .seats
        .iter()
        .filter_map(|seat| seat.team_ref.as_ref().map(|t| t.as_str()))
        .collect();
    if (team_based && distinct_teams.len() < 2)
        || r.seats.iter().any(|seat| {
            (!team_based && seat.team_ref.is_some()) || (team_based && seat.team_ref.is_none())
        })
    {
        return Err(NativeInitialError::ForeignSource);
    }
    let mut participants = Vec::new();
    let mut selection = Vec::new();
    for seat in &r.seats {
        // The reservation validates human ownership or AI sponsorship. Both
        // controllers must open the same sealed, admitted physical deck.
        let mut cards = Vec::new();
        let mut entry_ids = Vec::new();
        let mut companion_count = 0;
        for entry in &seat.entries {
            let zone = match entry.section.as_str() {
                "commander" => NativeInitialZone::Command,
                "main" => NativeInitialZone::Library,
                "companion" => NativeInitialZone::OutsideTheGame,
                "considering" | "sideboard" => continue,
                _ => return Err(NativeInitialError::ForeignSource),
            };
            let oracle_raw = entry
                .oracle_ref
                .as_str()
                .strip_prefix("scryfall:oracle:")
                .unwrap_or(entry.oracle_ref.as_str());
            let oracle = OracleId::try_from(oracle_raw.to_owned())
                .map_err(|_| NativeInitialError::ForeignSource)?;
            let quantity = entry
                .quantity
                .integer()
                .to_usize()
                .ok_or(NativeInitialError::Invalid)?;
            if zone == NativeInitialZone::OutsideTheGame {
                if quantity != 1 || companion_count != 0 {
                    return Err(NativeInitialError::ForeignSource);
                }
                companion_count = 1;
            }
            if cards
                .len()
                .checked_add(quantity)
                .is_none_or(|count| count > 100 + companion_count)
            {
                return Err(NativeInitialError::ForeignSource);
            }
            cards.extend((0..quantity).map(|_| NativeInitialCard {
                oracle_id: oracle.clone(),
                zone,
            }));
            entry_ids.extend(std::iter::repeat_n(entry.entry_id, quantity));
        }
        for entry in &seat.custom_entries {
            let zone = match entry.section.as_str() {
                "commander" => NativeInitialZone::Command,
                "main" => NativeInitialZone::Library,
                "companion" => NativeInitialZone::OutsideTheGame,
                "considering" | "sideboard" => continue,
                _ => return Err(NativeInitialError::ForeignSource),
            };
            let oracle = OracleId::try_from(entry.custom_card_revision_id.to_string())
                .map_err(|_| NativeInitialError::ForeignSource)?;
            let quantity = entry
                .quantity
                .integer()
                .to_usize()
                .ok_or(NativeInitialError::Invalid)?;
            if zone == NativeInitialZone::OutsideTheGame {
                if quantity != 1 || companion_count != 0 {
                    return Err(NativeInitialError::ForeignSource);
                }
                companion_count = 1;
            }
            if cards
                .len()
                .checked_add(quantity)
                .is_none_or(|count| count > 100 + companion_count)
            {
                return Err(NativeInitialError::ForeignSource);
            }
            cards.extend((0..quantity).map(|_| NativeInitialCard {
                oracle_id: oracle.clone(),
                zone,
            }));
            entry_ids.extend(std::iter::repeat_n(entry.entry_id, quantity));
        }
        let commander_starting_life: i64 =
            spellwake_engine::game::CommandZoneRules::variant_starting_life(
                40,
                TableVariant::from_profile_key(&r.profile.key),
            );
        participants.push(NativeInitialParticipant {
            seat_id: seat.seat_id,
            life: commander_starting_life.into(),
            cards,
        });
        selection.push(NativeInitialSelection {
            seat_id: seat.seat_id,
            entry_ids,
        });
    }
    let frozen_custom = collect_frozen_custom_cards(reservation, None);
    let version = if frozen_custom.is_empty() {
        COMMANDER_ROOT
    } else {
        COMMANDER_CUSTOM_ROOT
    };
    prepare_root(
        Root {
            version: version.into(),
            game_id: r.game_id,
            context_id,
            release_id: r.release.id,
            profile_id: r.profile.id,
            program_source_id: source.identity().clone(),
            first_player_seat_id,
            participants,
            entropy,
            entropy_reserve_v1: None,
            selected: Some(SelectedRoot::from_reserved(reservation, selection)?),
            match_custom_card_rules_snapshot: frozen_custom,
            table_variant: (TableVariant::from_profile_key(&r.profile.key)
                != TableVariant::StandardFfa)
                .then(|| r.profile.key.clone()),
            command_zone_format: None,
            planechase_enabled: r.planechase_enabled,
            range_of_influence: r.range_of_influence,
            seat_teams: map_reserved_seat_teams(&r.seats, &r.profile.key),
            designated_emperors: r
                .seats
                .iter()
                .filter(|seat| seat.is_emperor)
                .map(|seat| seat.seat_id)
                .collect(),
            playing_for_ante: r.playing_for_ante,
            scheduled_start: None,
            scheduled_permanents: Vec::new(),
        },
        source,
    )
}

fn prepare_root(
    root: Root,
    source: &NativeProgramSource,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    root.validate(source)?;
    let ids = root.ids();
    let bytes = serde_json::to_vec(&root).map_err(NativeInitialError::Json)?;
    if bytes.len() > MAX_ROOT_BYTES {
        return Err(NativeInitialError::Size);
    }
    let reference = NativeArtifactRef::for_bytes(
        ids.game_id,
        ids.context_id,
        NativeArtifactRole::Initial,
        &bytes,
    )?;
    let Initialized {
        candidate,
        roster,
        provenance,
    } = root.initialize(source)?;
    Ok(PreparedNativeOpening {
        bytes,
        reference,
        candidate,
        roster,
        provenance,
    })
}
/// Reconstruct from verified original bytes plus independently selected exact source.
/// # Errors
/// Rejects any original ref/source/header/roster substitution and actual native errors.
pub fn restore_initial(
    artifact: NativeArtifact,
    expected: &NativeInitialExpected,
    source: &NativeProgramSource,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    if artifact.reference() != expected.reference() {
        return Err(NativeInitialError::ForeignSource);
    }
    let reference = artifact.reference().clone();
    let bytes = artifact.into_bytes();
    if bytes.len() > MAX_ROOT_BYTES {
        return Err(NativeInitialError::Size);
    }
    let root: Root = crate::decode_wire_object(&bytes).map_err(NativeInitialError::Json)?;
    root.validate(source)?;
    let ids = root.ids();
    if ids.game_id != expected.ids.game_id
        || ids.context_id != expected.ids.context_id
        || ids.release_id != expected.ids.release_id
        || ids.profile_id != expected.ids.profile_id
        || root.roster() != expected.roster
    {
        return Err(NativeInitialError::ForeignSource);
    }
    let Initialized {
        candidate,
        roster,
        provenance,
    } = root.initialize(source)?;
    Ok(PreparedNativeOpening {
        bytes,
        reference,
        candidate,
        roster,
        provenance,
    })
}
/// Read the exact accepted Initial ref through private Store, then reconstruct it.
/// Expected tuple and source package must come from independent original authority.
/// # Errors
/// Rejects wrong/missing/corrupt bytes and all root/source/native construction errors.
pub fn load_initial(
    store: &NativeArtifactStore,
    expected: &NativeInitialExpected,
    source: &NativeProgramSource,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    let artifact = store.read(
        expected.reference(),
        expected.ids.game_id,
        expected.ids.context_id,
        NativeArtifactRole::Initial,
    )?;
    restore_initial(artifact, expected, source)
}

#[cfg(test)]
mod wire_baseline {
    use super::*;
    #[test]
    fn retained_predecessor_v1_wire_bytes_encode_identically() {
        // Generated by the exact pre-change Root encoder declaration, whose source
        // matches the retained predecessor SHA. This is a fixed wire vector only;
        // it does not establish source/runtime identity or initialize a game.
        let bytes = include_bytes!("../../../tests/fixtures/native-initial-v1-wire-golden.json");
        let root: Root = crate::decode_wire_object(bytes).unwrap();
        assert_eq!(root.version, "native-initial-v1");
        assert!(root.selected.is_none());
        assert_eq!(serde_json::to_vec(&root).unwrap(), bytes);
    }
}

#[test]
#[ignore = "requires the dynamic catalogue and matching vocabulary"]
fn commander_archenemy_deck_uses_compiled_schemes_and_replays() {
    use spellwake_engine::turn::{Step, TurnStart};
    let source = super::tests::source(NativeProgramPool::DynamicCatalog);
    let seats: Vec<_> = (0..4).map(SeatId).collect();
    let boss = seats[2];
    let mut seed = GameSeed::with_uniform_life(
        seats.clone(),
        boss,
        vec![],
        vec![],
        vec![],
        60.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&source.vocabulary),
        Arc::clone(&source.names),
    );
    seed.table_variant = TableVariant::Archenemy;
    seed.seat_teams = seats
        .iter()
        .map(|&s| (s, TeamId(u8::from(s != boss))))
        .collect();
    let pool = scheme_pool(source);
    let (index, expected_tokens) = pool
        .iter()
        .enumerate()
        .find_map(|(index, (_, card))| match card.name.as_str() {
            "Roots of All Evil" => Some((index, 5)),
            "The Iron Guardian Stirs" | "Look Skyward and Despair" => Some((index, 1)),
            _ => None,
        })
        .expect("compiled token scheme");
    let forest = source
        .catalogue
        .iter()
        .find(|(_, card)| card.name == "Forest")
        .unwrap()
        .0;
    seed.cards.push(
        source
            .registry
            .seed(forest, CardId(100), boss, ObjectDestination::LibraryBottom)
            .unwrap(),
    );
    let mut entropy = vec![0; 32];
    entropy[0] = u64::try_from(index).unwrap();
    let mut setup = OpeningSetup {
        seed,
        entropy: EntropyTape::new(entropy),
    };
    let mut classic = setup.clone();
    install_scheme_deck(source, &mut classic, 1, 20).unwrap();
    assert_eq!(
        classic.seed.archenemy.as_ref().unwrap().scheme_deck().len(),
        20
    );
    assert!(!classic.seed.archenemy.as_ref().unwrap().shared_life());
    let mut replay = setup.clone();
    install_scheme_deck(source, &mut setup, 1, 10).unwrap();
    install_scheme_deck(source, &mut replay, 1, 10).unwrap();
    let ae = setup.seed.archenemy.as_ref().unwrap();
    assert_eq!(Some(ae), replay.seed.archenemy.as_ref());
    assert_eq!(ae.scheme_deck().len(), 10);
    assert_eq!(ae.allies(), &[SeatId(0), SeatId(1), SeatId(3)]);
    let mut seen = BTreeSet::new();
    for card in ae.scheme_deck() {
        assert!(seen.insert(card.name.clone()));
        assert!(!ae.is_face_up(card.object_id));
    }
    use spellwake_engine::{
        game::{GameCommand, GameInput},
        object_identity::ObjectZone,
        priority::PriorityPhase,
        stack_window::WindowPhase,
    };
    let ids = super::tests::ids();
    let mut game = GameState::initialize_scheduled(
        GameId(ids.game_id.as_u128()),
        source.context(ids.release_id, ids.profile_id).unwrap(),
        setup.seed,
        TurnStart {
            number: 1,
            step: Step::Untap,
        },
    )
    .unwrap()
    .into_state();
    let mut seen_trigger = false;
    for _ in 0..32 {
        let ae = game.archenemy().unwrap();
        if let Some(revealed) = ae.last_set_in_motion() {
            assert!(seen.contains(&revealed.name));
            assert!(ae.is_face_up(revealed.object_id));
            assert!(
                game.execution()
                    .copiable_program(revealed.object_id)
                    .is_some()
            );
            seen_trigger |= !game.execution().window().entries().is_empty();
        }
        if !ae.departed().is_empty() {
            break;
        }
        // Roots of All Evil puts five Saprolings onto the battlefield at once.
        // Answer the same timestamp ordering prompt that the player sees.
        let (actor, command) = if let Some(pending) = game.pending_decision() {
            use spellwake_engine::{effects::DecisionReply, game::RuleFrame};
            let RuleFrame::TimestampOrder(frame) = pending.frame() else {
                panic!("unexpected scheme decision {:?}", pending.frame());
            };
            let order = frame.members().iter().map(|member| member.member).collect();
            (
                pending.chooser(),
                GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::TimestampOrder(order),
                },
            )
        } else {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                panic!(
                    "expected priority, got {:?}",
                    game.execution().window().phase()
                )
            };
            (holder, GameCommand::Pass)
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command,
            })
            .unwrap()
            .into_state();
    }
    let ae = game.archenemy().unwrap();
    assert!(seen_trigger, "scheme trigger should reach the stack");
    assert_eq!(ae.departed().len(), 1);
    assert!(!ae.is_face_up(ae.departed()[0].object_id));
    assert_eq!(ae.scheme_deck().back(), ae.departed().first());
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .iter()
            .filter(|obj| obj.zone() == ObjectZone::Battlefield)
            .count(),
        expected_tokens
    );
}
