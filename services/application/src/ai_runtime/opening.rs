//! Opening decisions with exactly one legal response.
use crate::player_wire::{
    DecisionKind, PlayerAction, PlayerChoice, PlayerCommand, PlayerDomain, PlayerSnapshot,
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
