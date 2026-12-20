//! Human game chat reuses message history without applying direct-contact eligibility.
use crate::{
    account::PublicAccountIdentity,
    commands::MessageBody,
    social::{DirectMessage, MessageCursor, validate_message_page},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

/// Maximum live presence status events projected on a single game chat page.
pub const MAX_GAME_CHAT_STATUS_EVENTS: usize = 32;

/// Live connection presence transition for a seated human participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameChatStatusKind {
    Disconnected,
    Reconnected,
}

/// Ephemeral in-match table status event rendered inline in table chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameChatStatusEvent {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub id: Uuid,
    pub kind: GameChatStatusKind,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub account_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub occurred_at: DateTime<Utc>,
}

/// Original submitted text and replay identity; the match comes from the path.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendGameMessage {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub request_id: Uuid,
    pub body: MessageBody,
}
/// One consistent participant roster, policy hint and immutable message page.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GameChatPage {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub account_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub match_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub conversation_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub participants: Vec<PublicAccountIdentity>,
    pub can_send: bool,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub items: Vec<DirectMessage>,
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub next_cursor: Option<MessageCursor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_events: Vec<GameChatStatusEvent>,
}
impl GameChatPage {
    /// Bind the response to the caller, match and exact descending request cursor.
    /// # Errors
    /// Rejects foreign/malformed rosters, author labels, identifiers or paging metadata.
    pub fn validate(
        &self,
        owner: Uuid,
        match_id: Uuid,
        before: Option<&MessageCursor>,
        limit: usize,
    ) -> Result<(), &'static str> {
        validate_message_page(&self.items, self.next_cursor.as_ref(), before, limit)?;
        if owner.is_nil()
            || self.account_id != owner
            || match_id.is_nil()
            || self.match_id != match_id
            || self.conversation_id.is_nil()
            || !(1..=6).contains(&self.participants.len())
            || !self.participants.iter().any(|p| p.id == owner)
            || self.participants.iter().any(|p| p.validate().is_err())
            || self
                .participants
                .windows(2)
                .any(|pair| pair[0].id >= pair[1].id)
            || self.items.iter().any(|m| {
                !self
                    .participants
                    .iter()
                    .any(|p| p.id == m.sender_id && p.username == m.author)
            })
            || self.status_events.len() > MAX_GAME_CHAT_STATUS_EVENTS
        {
            return Err("invalid game chat context");
        }
        if !self.status_events.is_empty() {
            let mut seen_ids = HashSet::with_capacity(self.status_events.len());
            for event in &self.status_events {
                if event.id.is_nil()
                    || event.account_id.is_nil()
                    || event.seat_id.is_nil()
                    || !seen_ids.insert(event.id)
                    || !self.participants.iter().any(|p| p.id == event.account_id)
                {
                    return Err("invalid game chat status event");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn game_chat_page_accepts_native_ai_seat_participants_and_replies() {
        let human_id = Uuid::from_u128(1);
        let basic_ai_id = Uuid::from_u128(2);
        let advanced_ai_id = Uuid::from_u128(3);
        let match_id = Uuid::from_u128(10);
        let conversation_id = Uuid::from_u128(20);
        let t1 = Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 1).unwrap();
        let t2 = Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 2).unwrap();

        let page = GameChatPage {
            account_id: human_id,
            match_id,
            conversation_id,
            participants: vec![
                PublicAccountIdentity {
                    id: human_id,
                    username: "HumanPlayer".to_owned(),
                    is_deleted: false,
                },
                PublicAccountIdentity {
                    id: basic_ai_id,
                    username: "AI_Bot_2".to_owned(),
                    is_deleted: false,
                },
                PublicAccountIdentity {
                    id: advanced_ai_id,
                    username: "AI_Advanced_3".to_owned(),
                    is_deleted: false,
                },
            ],
            can_send: true,
            items: vec![
                DirectMessage {
                    id: Uuid::from_u128(102),
                    sender_id: advanced_ai_id,
                    author: "AI_Advanced_3".to_owned(),
                    body: "Deal—let's handle that dragon first.".to_owned(),
                    sent_at: t2,
                    reactions: Vec::new(),
                },
                DirectMessage {
                    id: Uuid::from_u128(101),
                    sender_id: human_id,
                    author: "HumanPlayer".to_owned(),
                    body: "Truce for a turn?".to_owned(),
                    sent_at: t1,
                    reactions: Vec::new(),
                },
            ],
            next_cursor: None,
            status_events: vec![GameChatStatusEvent {
                id: Uuid::from_u128(201),
                kind: GameChatStatusKind::Disconnected,
                account_id: human_id,
                seat_id: Uuid::from_u128(301),
                occurred_at: t2,
            }],
        };

        assert_eq!(page.validate(human_id, match_id, None, 16), Ok(()));
    }

    #[test]
    fn game_chat_page_rejects_foreign_status_event_account() {
        let human_id = Uuid::from_u128(1);
        let match_id = Uuid::from_u128(10);
        let conversation_id = Uuid::from_u128(20);
        let t1 = Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 1).unwrap();

        let page = GameChatPage {
            account_id: human_id,
            match_id,
            conversation_id,
            participants: vec![PublicAccountIdentity {
                id: human_id,
                username: "HumanPlayer".to_owned(),
                is_deleted: false,
            }],
            can_send: true,
            items: vec![],
            next_cursor: None,
            status_events: vec![GameChatStatusEvent {
                id: Uuid::from_u128(201),
                kind: GameChatStatusKind::Disconnected,
                account_id: Uuid::from_u128(999),
                seat_id: Uuid::from_u128(301),
                occurred_at: t1,
            }],
        };

        assert_eq!(
            page.validate(human_id, match_id, None, 16),
            Err("invalid game chat status event")
        );
    }
}
