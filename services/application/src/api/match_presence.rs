//! Ephemeral per-match live-stream presence tracking for table chat status dividers.
//!
//! Tracks active SSE stream lifetimes per `(match_id, seat_id)` with a short grace
//! period so page refreshes and stream renewals never spam disconnect/reconnect notices.
use crate::game_chat::{GameChatStatusEvent, GameChatStatusKind, MAX_GAME_CHAT_STATUS_EVENTS};
use chrono::{DateTime, Utc};
use lru::LruCache;
use std::{
    collections::{HashMap, VecDeque},
    num::NonZeroUsize,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const MAX_TRACKED_MATCHES: usize = 8_192;
/// Minimum offline duration before emitting a "disconnected" divider (avoids reload/renewal flap).
pub(super) const DISCONNECT_GRACE: Duration = Duration::from_secs(5);

#[derive(Debug)]
struct SeatPresence {
    account_id: Uuid,
    active_streams: usize,
    pending_disconnect: Option<(Instant, DateTime<Utc>)>,
    emitted_disconnected: bool,
}

#[derive(Default)]
struct MatchPresenceState {
    seats: HashMap<Uuid, SeatPresence>,
    events: VecDeque<GameChatStatusEvent>,
}

impl MatchPresenceState {
    fn push_event(&mut self, event: GameChatStatusEvent) {
        if self.events.len() >= MAX_GAME_CHAT_STATUS_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn finalize_elapsed_disconnects(&mut self, now: Instant) {
        let mut newly_disconnected = Vec::new();
        for (&seat_id, seat) in &mut self.seats {
            if seat.active_streams == 0
                && !seat.emitted_disconnected
                && let Some((dropped_at, occurred_at)) = seat.pending_disconnect
                && now.saturating_duration_since(dropped_at) >= DISCONNECT_GRACE
            {
                seat.pending_disconnect = None;
                seat.emitted_disconnected = true;
                newly_disconnected.push(GameChatStatusEvent {
                    id: Uuid::new_v4(),
                    kind: GameChatStatusKind::Disconnected,
                    account_id: seat.account_id,
                    seat_id,
                    occurred_at,
                });
            }
        }
        newly_disconnected.sort_by_key(|e| (e.occurred_at, e.seat_id));
        for event in newly_disconnected {
            self.push_event(event);
        }
    }
}

#[derive(Clone)]
pub(super) struct MatchPresenceTracker {
    matches: Arc<Mutex<LruCache<Uuid, MatchPresenceState>>>,
}

impl MatchPresenceTracker {
    pub(super) fn new() -> Self {
        let capacity =
            NonZeroUsize::new(MAX_TRACKED_MATCHES).expect("MAX_TRACKED_MATCHES is non-zero");
        Self {
            matches: Arc::new(Mutex::new(LruCache::new(capacity))),
        }
    }

    /// Record an active live game stream for `(match_id, seat_id, account_id)`.
    /// Dropping the returned guard starts the disconnect grace window when no
    /// other stream remains open for the same seat.
    pub(super) fn connect(
        &self,
        match_id: Uuid,
        seat_id: Uuid,
        account_id: Uuid,
    ) -> MatchPresenceGuard {
        self.connect_at(match_id, seat_id, account_id, Instant::now(), Utc::now())
    }

    fn connect_at(
        &self,
        match_id: Uuid,
        seat_id: Uuid,
        account_id: Uuid,
        now: Instant,
        wall_now: DateTime<Utc>,
    ) -> MatchPresenceGuard {
        if let Ok(mut guard) = self.matches.lock() {
            let state = guard.get_or_insert_mut(match_id, MatchPresenceState::default);
            state.finalize_elapsed_disconnects(now);
            let mut emit_reconnected = false;
            let seat = state.seats.entry(seat_id).or_insert(SeatPresence {
                account_id,
                active_streams: 0,
                pending_disconnect: None,
                emitted_disconnected: false,
            });
            seat.account_id = account_id;
            seat.active_streams = seat.active_streams.saturating_add(1);
            seat.pending_disconnect = None;
            if seat.emitted_disconnected {
                seat.emitted_disconnected = false;
                emit_reconnected = true;
            }
            if emit_reconnected {
                state.push_event(GameChatStatusEvent {
                    id: Uuid::new_v4(),
                    kind: GameChatStatusKind::Reconnected,
                    account_id,
                    seat_id,
                    occurred_at: wall_now,
                });
            }
        }
        MatchPresenceGuard {
            matches: Arc::clone(&self.matches),
            match_id,
            seat_id,
            released: false,
        }
    }

    /// Return chronological disconnect/reconnect events for `match_id`, finalizing
    /// any seats whose disconnect grace period has elapsed.
    pub(super) fn events_for_match(&self, match_id: Uuid) -> Vec<GameChatStatusEvent> {
        self.events_for_match_at(match_id, Instant::now())
    }

    fn events_for_match_at(&self, match_id: Uuid, now: Instant) -> Vec<GameChatStatusEvent> {
        let Ok(mut guard) = self.matches.lock() else {
            return Vec::new();
        };
        let Some(state) = guard.get_mut(&match_id) else {
            return Vec::new();
        };
        state.finalize_elapsed_disconnects(now);
        state.events.iter().cloned().collect()
    }
}

pub(super) struct MatchPresenceGuard {
    matches: Arc<Mutex<LruCache<Uuid, MatchPresenceState>>>,
    match_id: Uuid,
    seat_id: Uuid,
    released: bool,
}

impl MatchPresenceGuard {
    fn release_at(&mut self, now: Instant, wall_now: DateTime<Utc>) {
        if self.released {
            return;
        }
        self.released = true;
        if let Ok(mut guard) = self.matches.lock()
            && let Some(state) = guard.get_mut(&self.match_id)
            && let Some(seat) = state.seats.get_mut(&self.seat_id)
        {
            seat.active_streams = seat.active_streams.saturating_sub(1);
            if seat.active_streams == 0 && !seat.emitted_disconnected {
                seat.pending_disconnect = Some((now, wall_now));
            }
        }
    }
}

impl Drop for MatchPresenceGuard {
    fn drop(&mut self) {
        self.release_at(Instant::now(), Utc::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn quick_reload_within_grace_period_emits_zero_events() {
        let tracker = MatchPresenceTracker::new();
        let match_id = Uuid::from_u128(10);
        let seat_id = Uuid::from_u128(20);
        let account_id = Uuid::from_u128(30);
        let t0 = Instant::now();
        let w0 = Utc.with_ymd_and_hms(2026, 12, 19, 15, 0, 0).unwrap();

        let mut g1 = tracker.connect_at(match_id, seat_id, account_id, t0, w0);
        g1.release_at(
            t0 + Duration::from_secs(1),
            w0 + chrono::Duration::seconds(1),
        );

        // Reconnect 2s later (under DISCONNECT_GRACE = 5s).
        let _g2 = tracker.connect_at(
            match_id,
            seat_id,
            account_id,
            t0 + Duration::from_secs(3),
            w0 + chrono::Duration::seconds(3),
        );

        assert!(
            tracker
                .events_for_match_at(match_id, t0 + Duration::from_secs(12))
                .is_empty()
        );
    }

    #[test]
    fn disconnect_beyond_grace_emits_disconnected_then_reconnected_on_return() {
        let tracker = MatchPresenceTracker::new();
        let match_id = Uuid::from_u128(10);
        let seat_id = Uuid::from_u128(20);
        let account_id = Uuid::from_u128(30);
        let t0 = Instant::now();
        let w0 = Utc.with_ymd_and_hms(2026, 12, 19, 15, 0, 0).unwrap();

        let mut g1 = tracker.connect_at(match_id, seat_id, account_id, t0, w0);
        g1.release_at(
            t0 + Duration::from_secs(2),
            w0 + chrono::Duration::seconds(2),
        );

        // Before grace elapses: no event yet.
        assert!(
            tracker
                .events_for_match_at(match_id, t0 + Duration::from_secs(6))
                .is_empty()
        );

        // After grace elapses: single "disconnected" event anchored at drop time.
        let events = tracker.events_for_match_at(match_id, t0 + Duration::from_secs(8));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, GameChatStatusKind::Disconnected);
        assert_eq!(events[0].account_id, account_id);
        assert_eq!(events[0].seat_id, seat_id);
        assert_eq!(events[0].occurred_at, w0 + chrono::Duration::seconds(2));

        // Returning after disconnect emits "reconnected".
        let _g2 = tracker.connect_at(
            match_id,
            seat_id,
            account_id,
            t0 + Duration::from_secs(15),
            w0 + chrono::Duration::seconds(15),
        );
        let events = tracker.events_for_match_at(match_id, t0 + Duration::from_secs(16));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, GameChatStatusKind::Disconnected);
        assert_eq!(events[1].kind, GameChatStatusKind::Reconnected);
        assert_eq!(events[1].occurred_at, w0 + chrono::Duration::seconds(15));
    }
}
