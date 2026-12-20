//! Opening-hand policy for ordinary mulligans and charged London bottoms.
//! Only the acting controller's visible hand and current offers are inputs.
use super::affordances::ParsedManaCost;
use crate::player_wire::{
    DecisionKind, PlayerAction, PlayerCardType, PlayerChoice, PlayerCommand, PlayerDomain,
    PlayerHandle, PlayerObjectIdentity, PlayerSnapshot, PlayerZone, PlayerZoneKind,
};
use uuid::Uuid;

/// Return a validated command ONLY when the opening decision has a single forced
/// option (e.g. a mandatory keep at hand size 0 or 1-option confirmation), leaving
/// genuine mulligan and London-bottom decisions to the AI model so it can weigh
/// mana colors, deck archetype, matchup, and keepable 1-land or combo hands.
pub(super) fn forced_opening_command(snapshot: &PlayerSnapshot) -> Option<PlayerCommand> {
    let [decision] = snapshot.decisions.as_slice() else {
        return None;
    };
    let viewer = snapshot.viewer_seat_id;
    if decision.kind != DecisionKind::Mulligan || !decision.responding_seat_ids.contains(&viewer) {
        return None;
    }
    let PlayerDomain::Options {
        options,
        query: None,
    } = &decision.domain
    else {
        return None;
    };
    if options.len() != 1 {
        return None;
    }
    let only = options.first()?;
    let command = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: snapshot.basis.clone(),
        action: PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Option {
                option: only.handle.clone(),
            },
        },
    };
    let roster: Vec<_> = snapshot.players.iter().map(|p| p.seat_id).collect();
    decision
        .validate_response(&command, viewer, &roster, &[])
        .ok()?;
    Some(command)
}

/// Return a validated command for a standard opening decision. Special
/// options such as exiling a hand to redraw stay with the strategy model.
pub(super) fn opening_command(snapshot: &PlayerSnapshot) -> Option<PlayerCommand> {
    let [decision] = snapshot.decisions.as_slice() else {
        return None;
    };
    let viewer = snapshot.viewer_seat_id;
    if !matches!(decision.kind, DecisionKind::Mulligan | DecisionKind::Bottom)
        || !decision.responding_seat_ids.contains(&viewer)
    {
        return None;
    }
    let hand = Hand::from_snapshot(snapshot)?;
    let response = match (decision.kind, &decision.domain) {
        (
            DecisionKind::Mulligan,
            PlayerDomain::Options {
                options,
                query: None,
            },
        ) => {
            let keep = options
                .iter()
                .find(|o| o.label == "Keep" || o.label.starts_with("Keep "))?;
            let kept_size = keep
                .label
                .strip_prefix("Keep ")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or_else(|| hand.lands.len() + hand.spells.len());
            let choice = match options.len() {
                1 => keep,
                2 => {
                    let redraw = options
                        .iter()
                        .find(|o| o.label.to_ascii_lowercase().contains("mulligan"))?;
                    if hand.keep(kept_size) { keep } else { redraw }
                }
                _ => return None,
            };
            PlayerChoice::Option {
                option: choice.handle.clone(),
            }
        }
        (
            DecisionKind::Bottom,
            PlayerDomain::Objects {
                minimum, maximum, ..
            },
        ) if minimum == maximum => PlayerChoice::Objects {
            objects: hand.bottom(minimum.as_rules_integer().to_usize()?)?,
        },
        _ => return None,
    };
    let command = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: snapshot.basis.clone(),
        action: PlayerAction::Choose {
            decision: decision.decision.clone(),
            response,
        },
    };
    let roster: Vec<_> = snapshot.players.iter().map(|p| p.seat_id).collect();
    decision
        .validate_response(&command, viewer, &roster, &[])
        .ok()?;
    Some(command)
}

#[derive(Default)]
struct Hand<'a> {
    lands: Vec<&'a PlayerHandle>,
    spells: Vec<(u32, &'a PlayerHandle)>,
}

impl<'a> Hand<'a> {
    fn from_snapshot(snapshot: &'a PlayerSnapshot) -> Option<Self> {
        let viewer = snapshot.viewer_seat_id;
        let PlayerZone::Visible {
            handle, objects, ..
        } = snapshot.zones.iter().find(|zone| {
            zone.zone_type() == PlayerZoneKind::Hand && zone.owner_seat_id() == Some(viewer)
        })?
        else {
            return None;
        };
        let mut hand = Self::default();
        for id in objects {
            let card = snapshot.visible_objects.iter().find(|card| {
                card.handle == *id && card.zone == *handle && card.owner_seat_id == viewer
            })?;
            let PlayerObjectIdentity::Known {
                characteristics, ..
            } = &card.identity
            else {
                return None;
            };
            if card
                .public_properties
                .as_ref()?
                .card_types
                .contains(&PlayerCardType::Land)
            {
                hand.lands.push(id);
            } else {
                let cost = characteristics
                    .mana_cost
                    .as_deref()
                    .map_or(u32::MAX, |raw| {
                        let mana = ParsedManaCost::parse(raw);
                        mana.total().saturating_add(mana.x_count)
                    });
                hand.spells.push((cost, id));
            }
        }
        Some(hand)
    }

    fn keep(&self, kept_size: usize) -> bool {
        // Under standard London mulligan the hand still has 7 cards when deciding
        // whether to keep; evaluate against the effective kept hand size.
        let size = kept_size.min(self.lands.len() + self.spells.len());
        if size <= 4 {
            return true;
        }
        let cheapest = self
            .spells
            .iter()
            .map(|(cost, _)| *cost)
            .min()
            .unwrap_or(u32::MAX);
        match self.lands.len() {
            2..=5 => cheapest <= 3 || size <= 6,
            1 => size == 5 && cheapest <= 1,
            _ => false,
        }
    }

    fn bottom(mut self, count: usize) -> Option<Vec<PlayerHandle>> {
        let remaining = (self.lands.len() + self.spells.len()).checked_sub(count)?;
        // Preserve two lands in a five-card hand and three in a six-card
        // hand. Spend the remaining slots on the cheapest spells.
        let spare_lands = self.lands.len().saturating_sub(remaining / 2).min(count);
        self.spells
            .sort_by_key(|(cost, _)| std::cmp::Reverse(*cost));
        let (reserve, surplus) = self.lands.split_at(self.lands.len() - spare_lands);
        Some(
            surplus
                .iter()
                .copied()
                .chain(self.spells.into_iter().map(|(_, id)| id))
                .chain(reserve.iter().copied())
                .take(count)
                .cloned()
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_balanced_curve_and_bottom_surplus_mana_before_cheap_spells() {
        let cards: Vec<_> = (1..=7)
            .map(|n| PlayerHandle::try_from(format!("n1.{}", Uuid::from_u128(n))).unwrap())
            .collect();
        let mut hand = Hand {
            lands: cards[..4].iter().collect(),
            spells: vec![(5, &cards[4]), (6, &cards[5]), (7, &cards[6])],
        };
        assert!(!hand.keep(7));
        hand.spells[0].0 = 2;
        assert!(hand.keep(7));
        let bottom = hand.bottom(3).unwrap();
        assert_eq!(bottom.len(), 3);
        assert_eq!(
            bottom.iter().filter(|id| cards[..4].contains(id)).count(),
            2
        );
        assert!(bottom.contains(&cards[6]));
    }
}
