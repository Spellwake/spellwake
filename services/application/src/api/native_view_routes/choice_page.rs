use crate::player_wire::{
    DecisionKind, PlayerChoicePage, PlayerChoiceQuery, PlayerDecision, PlayerDomain, PlayerOption,
    PlayerSnapshot, PlayerViewRequest,
};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    request: PlayerChoiceQuery,
    text: String,
}

// Only compact the outgoing human view. Command validation, receipts and bots
// retain the complete original list of issued handles. The decision itself is
// the opaque lookup key because it identifies exactly one immutable list.
fn searchable(d: &PlayerDecision) -> Option<&[PlayerOption]> {
    match &d.domain {
        PlayerDomain::Options {
            options,
            query: None,
        } if d.kind == DecisionKind::CardName && options.len() > 100 => Some(options),
        _ => None,
    }
}

fn compact(d: &mut PlayerDecision) {
    if searchable(d).is_some() {
        d.domain = PlayerDomain::Options {
            options: Vec::new(),
            query: Some(d.decision.clone()),
        };
    }
}

pub(in crate::api) fn participant_snapshot(mut snapshot: PlayerSnapshot) -> PlayerSnapshot {
    for d in &mut snapshot.decisions {
        if d.responding_seat_ids.contains(&snapshot.viewer_seat_id) {
            compact(d);
        }
    }
    snapshot
}

impl Search {
    pub(super) fn valid(&self, game: Uuid) -> bool {
        self.request.basis.game_id == game
            && self.request.validate().is_ok()
            && self.text.len() <= 1024
            && !self.text.contains('\0')
    }

    pub(super) fn view(&self) -> PlayerViewRequest {
        PlayerViewRequest {
            game_id: self.request.basis.game_id,
            context_id: self.request.basis.context_id,
        }
    }

    pub(super) fn resolve(&self, snapshot: &PlayerSnapshot) -> Option<PlayerChoicePage> {
        if self.request.basis != snapshot.basis {
            return None;
        }
        let d = snapshot
            .decisions
            .iter()
            .find(|d| d.decision == self.request.decision)?;
        self.page(d, snapshot.viewer_seat_id)
    }

    fn page(&self, d: &PlayerDecision, viewer: Uuid) -> Option<PlayerChoicePage> {
        let q = &self.request;
        if d.basis != q.basis
            || d.decision != q.decision
            || d.decision != q.query
            || !d.responding_seat_ids.contains(&viewer)
        {
            return None;
        }
        let needle = self.text.trim().to_lowercase();
        let mut matches = searchable(d)?
            .iter()
            .filter(|o| o.label.to_lowercase().contains(&needle));
        if let Some(cursor) = &q.cursor {
            matches.find(|o| &o.handle == cursor)?;
        }
        let limit = usize::try_from(q.limit.get()).ok()?;
        let options: Vec<_> = matches.by_ref().take(limit).cloned().collect();
        let next_cursor = if matches.next().is_some() {
            Some(options.last()?.handle.clone())
        } else {
            None
        };
        let page = PlayerChoicePage {
            basis: q.basis.clone(),
            viewer_seat_id: viewer,
            decision: q.decision.clone(),
            query: q.query.clone(),
            cursor: q.cursor.clone(),
            next_cursor,
            options,
        };
        page.validate(q, viewer).ok()?;
        Some(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_wire::{DecisionVisibility, PlayerBasis};

    #[test]
    fn choice_pages_keep_original_handles_and_reject_unrelated_reads() {
        let viewer = Uuid::from_u128(3);
        let mut d = PlayerDecision {
            sector_subject: None,
            copy_preview: None,
            basis: PlayerBasis {
                game_id: Uuid::from_u128(1),
                context_id: Uuid::from_u128(2),
                epoch: 1.into(),
                revision: 2.into(),
            },
            decision: "pick-name".to_owned().try_into().unwrap(),
            kind: DecisionKind::CardName,
            subject_label: None,
            casting_source: None,
            responding_seat_ids: vec![viewer],
            visibility: DecisionVisibility::RespondingSeat,
            domain: PlayerDomain::Options {
                options: (0..110)
                    .map(|i| PlayerOption {
                        take_effect: None,
                        option_object: None,
                        copy_choice: None,
                        handle: format!("handle-{i}").try_into().unwrap(),
                        label: format!("Card {i}"),
                    })
                    .collect(),
                query: None,
            },
            deadline_at: None,
        };
        let mut search = Search {
            text: "CARD 10".into(),
            request: PlayerChoiceQuery {
                basis: d.basis.clone(),
                decision: d.decision.clone(),
                query: d.decision.clone(),
                cursor: None,
                limit: 10.into(),
            },
        };
        let first = search.page(&d, viewer).unwrap();
        assert_eq!(first.options.len(), 10);
        assert_eq!(first.options[0].handle.as_str(), "handle-10");
        search.request.cursor = first.next_cursor;
        let last = search.page(&d, viewer).unwrap();
        assert_eq!(last.options.len(), 1);
        assert_eq!(last.options[0].handle.as_str(), "handle-109");
        assert!(last.next_cursor.is_none());
        assert!(search.page(&d, Uuid::from_u128(4)).is_none());
        search.text = "other".into();
        assert!(search.page(&d, viewer).is_none());
        search.text = String::new();
        search.request.query = "unrelated".to_owned().try_into().unwrap();
        assert!(search.page(&d, viewer).is_none());
        search.request.query = d.decision.clone();
        search.request.basis.revision = 3.into();
        assert!(search.page(&d, viewer).is_none());
        compact(&mut d);
        assert!(
            matches!(d.domain, PlayerDomain::Options { options, query: Some(key) }
            if options.is_empty() && key == d.decision)
        );
    }
}
