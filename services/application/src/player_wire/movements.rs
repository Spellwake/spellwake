//! Viewer-safe movement continuity wire contract (`sources[] -> destinations[]`).
//!
//! Shape checks enforce structural bounds, deterministic event ordering, and
//! strict anonymous-endpoint invariants (no handle or stack handle may ever be
//! attached to an anonymous endpoint). Native visibility and continuity
//! authorization remain responsibilities of the trusted server projector.
use super::*;
use crate::amount::Amount;
use std::collections::BTreeSet;

/// Authoritative continuity mode distinguishing genuine forward transitions
/// from reconnect/initial restores and replay timeline seeks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerMovementContinuityMode {
    Forward,
    SnapshotReset,
    ReplaySeek,
}

/// Top-level semantic category for a projected movement event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerMovementCategory {
    Zone,
    BattlefieldState,
    Combat,
    Creation,
    Relationship,
    Hidden,
    Stack,
}

/// Typed gameplay reason describing why a movement or state transition occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerMovementReason {
    Draw,
    CastAnnounce,
    CastCommit,
    ResolvePermanent,
    ResolveSpell,
    Counter,
    Discard,
    Mill,
    Destroy,
    Sacrifice,
    Exile,
    ReturnToHand,
    Reanimate,
    Search,
    PutTop,
    PutBottom,
    Tap,
    Untap,
    Transform,
    TurnFaceUp,
    TurnFaceDown,
    DeclareAttacker,
    DeclareBlocker,
    CombatDamage,
    RemoveFromCombat,
    TokenCreated,
    SpellCopyCreated,
    CopyCeased,
    Attach,
    Detach,
    ControlChange,
    Merge,
    Separate,
    Reveal,
    Conceal,
    Shuffle,
    Reorder,
    ZoneChange,
}

/// Zone classification for movement endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerMovementZone {
    Library,
    Hand,
    Battlefield,
    Graveyard,
    Stack,
    Exile,
    Command,
    Sideboard,
    Outside,
}

impl From<PlayerZoneKind> for PlayerMovementZone {
    fn from(value: PlayerZoneKind) -> Self {
        match value {
            PlayerZoneKind::Library => Self::Library,
            PlayerZoneKind::Hand => Self::Hand,
            PlayerZoneKind::Battlefield => Self::Battlefield,
            PlayerZoneKind::Graveyard => Self::Graveyard,
            PlayerZoneKind::Stack => Self::Stack,
            PlayerZoneKind::Exile => Self::Exile,
            PlayerZoneKind::Command => Self::Command,
            PlayerZoneKind::OutsideTheGame
            | PlayerZoneKind::Ante
            | PlayerZoneKind::AbsolutelyRemoved => Self::Outside,
        }
    }
}

/// Whether this endpoint carries viewer-authorized identity or anonymous zone motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerMovementVisibility {
    Known,
    Anonymous,
}

/// Optional position hint for ordered piles such as libraries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerMovementPositionHint {
    Top,
    Bottom,
    Unknown,
}

/// One source or destination participant in a general `sources[] -> destinations[]` transition.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerMovementEndpoint {
    /// Present ONLY when the viewer is legitimately entitled to track continuity of
    /// this object; strictly omitted across concealed/shuffled boundaries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<PlayerHandle>,
    /// Present when the endpoint is a visible stack entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_handle: Option<PlayerHandle>,
    pub zone: PlayerMovementZone,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub owner_seat_id: Uuid,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::identifiers::present_uuid"
    )]
    pub controller_seat_id: Option<Uuid>,
    pub visibility: PlayerMovementVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_hint: Option<PlayerMovementPositionHint>,
    /// Positive count for anonymous batch motion (e.g. opponent draws or shuffles).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

impl PlayerMovementEndpoint {
    pub(crate) fn valid(&self, roster: &[Uuid]) -> bool {
        if !roster.contains(&self.owner_seat_id)
            || self
                .controller_seat_id
                .is_some_and(|seat| !roster.contains(&seat))
        {
            return false;
        }
        if self.count == Some(0) {
            return false;
        }
        match self.visibility {
            PlayerMovementVisibility::Anonymous => {
                // Hard privacy invariant: anonymous endpoints NEVER carry linkable handles.
                self.handle.is_none() && self.stack_handle.is_none()
            }
            PlayerMovementVisibility::Known => {
                (self.handle.is_some() || self.stack_handle.is_some())
                    && self.count.is_none_or(|c| c == 1)
            }
        }
    }
}

/// One viewer-authorized movement or state-change fact in a batch.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerMovementEvent {
    pub event_sequence: Amount,
    pub batch_id: String,
    pub category: PlayerMovementCategory,
    pub reason: PlayerMovementReason,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub sources: Vec<PlayerMovementEndpoint>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub destinations: Vec<PlayerMovementEndpoint>,
    pub breaks_continuity: bool,
}

impl PlayerMovementEvent {
    pub(crate) fn valid(&self, roster: &[Uuid]) -> bool {
        !self.batch_id.is_empty()
            && display_text(&self.batch_id, 128)
            && (!self.sources.is_empty() || !self.destinations.is_empty())
            && list(&self.sources)
            && list(&self.destinations)
            && self.sources.iter().all(|ep| ep.valid(roster))
            && self.destinations.iter().all(|ep| ep.valid(roster))
    }
}

/// Viewer-authorized handle continuity across a handle rotation for an object or
/// stack entry that remained continuously visible without crossing a hidden boundary.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerHandleContinuity {
    pub previous_handle: PlayerHandle,
    pub current_handle: PlayerHandle,
}

/// Authoritative movement batch attached to a delivered `PlayerSnapshot`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerMovementBatch {
    /// Exclusive start event sequence covered by this batch.
    pub from_event_sequence: Amount,
    /// Inclusive end event sequence; must match `snapshot.through_event_sequence`.
    pub to_event_sequence: Amount,
    pub continuity_mode: PlayerMovementContinuityMode,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub events: Vec<PlayerMovementEvent>,
    /// Coalesce simultaneous chance actions without disclosing outcomes or participants.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coin_flipped: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub die_rolled: bool,
    /// Optional stationary handle-rotation continuity for continuously visible objects
    /// and stack items whose opaque handle rotated between snapshots.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub handle_continuity: Vec<PlayerHandleContinuity>,
}

impl PlayerMovementBatch {
    /// Validate structural, ordering, sequence, and privacy invariants against
    /// the enclosing snapshot's frontier, current visible handles, and roster.
    pub fn validate(
        &self,
        through_sequence: &Amount,
        current_objects: &BTreeSet<PlayerHandle>,
        current_stack: &BTreeSet<PlayerHandle>,
        roster: &[Uuid],
    ) -> Result<(), InvalidPlayerWire> {
        if self.valid(through_sequence, current_objects, current_stack, roster) {
            Ok(())
        } else {
            Err(InvalidPlayerWire)
        }
    }

    pub(crate) fn valid(
        &self,
        through_sequence: &Amount,
        current_objects: &BTreeSet<PlayerHandle>,
        current_stack: &BTreeSet<PlayerHandle>,
        roster: &[Uuid],
    ) -> bool {
        if &self.to_event_sequence != through_sequence
            || self.from_event_sequence > self.to_event_sequence
            || !list(&self.events)
            || !list(&self.handle_continuity)
        {
            return false;
        }
        if (self.coin_flipped || self.die_rolled)
            && (self.continuity_mode != PlayerMovementContinuityMode::Forward
                || self.from_event_sequence == self.to_event_sequence)
        {
            return false;
        }
        if self.continuity_mode != PlayerMovementContinuityMode::Forward
            && (!self.events.is_empty() || !self.handle_continuity.is_empty())
        {
            return false;
        }
        if self.from_event_sequence == self.to_event_sequence && !self.events.is_empty() {
            return false;
        }
        for (idx, event) in self.events.iter().enumerate() {
            if !event.valid(roster)
                || event.event_sequence <= self.from_event_sequence
                || event.event_sequence > self.to_event_sequence
            {
                return false;
            }
            if idx > 0 && self.events[idx - 1].event_sequence > event.event_sequence {
                return false;
            }
        }
        let mut prev_seen = BTreeSet::new();
        let mut curr_seen = BTreeSet::new();
        for link in &self.handle_continuity {
            if link.previous_handle == link.current_handle
                || !prev_seen.insert(&link.previous_handle)
                || !curr_seen.insert(&link.current_handle)
                || (!current_objects.contains(&link.current_handle)
                    && !current_stack.contains(&link.current_handle))
            {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle(s: &str) -> PlayerHandle {
        PlayerHandle::try_from(s.to_owned()).unwrap()
    }

    #[test]
    fn movement_batch_enforces_anonymous_privacy_and_sequence_bounds() {
        let seat_a = Uuid::from_u128(1);
        let seat_b = Uuid::from_u128(2);
        let roster = [seat_a, seat_b];
        let mut objects = BTreeSet::new();
        objects.insert(handle("n1.after"));
        let stack = BTreeSet::new();

        // Valid forward draw (anonymous source -> known destination)
        let valid = PlayerMovementBatch {
            from_event_sequence: Amount::from(4),
            to_event_sequence: Amount::from(5),
            continuity_mode: PlayerMovementContinuityMode::Forward,
            events: vec![PlayerMovementEvent {
                event_sequence: Amount::from(5),
                batch_id: "ev-5-1".into(),
                category: PlayerMovementCategory::Zone,
                reason: PlayerMovementReason::Draw,
                sources: vec![PlayerMovementEndpoint {
                    handle: None,
                    stack_handle: None,
                    zone: PlayerMovementZone::Library,
                    owner_seat_id: seat_a,
                    controller_seat_id: None,
                    visibility: PlayerMovementVisibility::Anonymous,
                    position_hint: Some(PlayerMovementPositionHint::Top),
                    count: Some(1),
                }],
                destinations: vec![PlayerMovementEndpoint {
                    handle: Some(handle("n1.after")),
                    stack_handle: None,
                    zone: PlayerMovementZone::Hand,
                    owner_seat_id: seat_a,
                    controller_seat_id: None,
                    visibility: PlayerMovementVisibility::Known,
                    position_hint: None,
                    count: None,
                }],
                breaks_continuity: true,
            }],
            coin_flipped: false,
            die_rolled: false,
            handle_continuity: vec![],
        };
        assert!(
            valid
                .validate(&Amount::from(5), &objects, &stack, &roster)
                .is_ok()
        );
        let json = serde_json::to_string(&valid).unwrap();
        let decoded: PlayerMovementBatch = serde_json::from_str(&json).unwrap();
        assert!(decoded == valid);

        // Anonymous endpoint with a handle MUST be rejected.
        let mut leaked = valid.clone();
        leaked.events[0].sources[0].handle = Some(handle("n1.leaked"));
        assert!(
            leaked
                .validate(&Amount::from(5), &objects, &stack, &roster)
                .is_err()
        );

        // Zero count MUST be rejected.
        let mut zero_count = valid.clone();
        zero_count.events[0].sources[0].count = Some(0);
        assert!(
            zero_count
                .validate(&Amount::from(5), &objects, &stack, &roster)
                .is_err()
        );

        // Non-forward mode with events MUST be rejected.
        let mut bad_reset = valid.clone();
        bad_reset.continuity_mode = PlayerMovementContinuityMode::SnapshotReset;
        assert!(
            bad_reset
                .validate(&Amount::from(5), &objects, &stack, &roster)
                .is_err()
        );

        let mut chance = valid.clone();
        chance.coin_flipped = true;
        chance.die_rolled = true;
        let encoded = serde_json::to_value(&chance).unwrap();
        assert_eq!(encoded["coinFlipped"], true);
        assert_eq!(encoded["dieRolled"], true);
        assert!(chance.valid(&Amount::from(5), &objects, &stack, &roster));
        chance.events.clear();
        chance.continuity_mode = PlayerMovementContinuityMode::ReplaySeek;
        assert!(!chance.valid(&Amount::from(5), &objects, &stack, &roster));

        // Replay-seek with empty events is valid.
        let seek = PlayerMovementBatch {
            from_event_sequence: Amount::from(5),
            to_event_sequence: Amount::from(5),
            continuity_mode: PlayerMovementContinuityMode::ReplaySeek,
            events: vec![],
            coin_flipped: false,
            die_rolled: false,
            handle_continuity: vec![],
        };
        assert!(
            seek.validate(&Amount::from(5), &objects, &stack, &roster)
                .is_ok()
        );
    }
}
