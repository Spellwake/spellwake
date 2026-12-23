//! A read of the current head's proposed declaration. A negative answer
//! concerns the submitted rows only. Further picks may make them legal.
use super::{
    ApiState, IdentifierPath, Page, Request, Response, State, native_delivery_routes, participant,
};
use crate::{
    native_game::NativeScope,
    player_wire::{
        PlayerAction, PlayerBasis, PlayerChoice, PlayerCommand, PlayerDomain, PlayerHandle,
        PlayerSnapshot, PlayerViewRequest,
    },
};
use serde::{Deserialize, Serialize};
use spellwake_engine::{combat::CombatError, effects::EffectError, game::GameError};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Query {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    viewer_seat_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::object")]
    command: Box<PlayerCommand>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Confirmation {
    basis: PlayerBasis,
    viewer_seat_id: Uuid,
    request_id: Uuid,
    decision: PlayerHandle,
    can_submit: bool,
}

impl Query {
    fn valid(&self, game: Uuid) -> bool {
        self.command.basis.game_id == game
            && self.command.validate().is_ok()
            && matches!(
                &self.command.action,
                PlayerAction::Choose {
                    response: PlayerChoice::Attackers { .. } | PlayerChoice::Blockers { .. },
                    ..
                }
            )
    }

    pub(super) fn resolve(
        &self,
        snapshot: &PlayerSnapshot,
        scope: &NativeScope<'_>,
    ) -> Result<Option<Confirmation>, crate::native_game::NativeBridgeError> {
        if self.viewer_seat_id != snapshot.viewer_seat_id
            || self.viewer_seat_id != scope.viewer_seat_id()
            || self.command.basis != snapshot.basis
            || &snapshot.basis != scope.basis()
        {
            return Ok(None);
        }
        let PlayerAction::Choose { decision, response } = &self.command.action else {
            return Ok(None);
        };
        let Some(offered) = snapshot.decisions.iter().find(|d| {
            d.decision == *decision
                && d.basis == snapshot.basis
                && d.responding_seat_ids.contains(&self.viewer_seat_id)
        }) else {
            return Ok(None);
        };
        if !matches!(
            (&offered.domain, response),
            (
                PlayerDomain::Attackers { .. },
                PlayerChoice::Attackers { .. }
            ) | (PlayerDomain::Blockers { .. }, PlayerChoice::Blockers { .. })
        ) {
            return Ok(None);
        }
        let roster = snapshot
            .players
            .iter()
            .map(|p| p.seat_id)
            .collect::<Vec<_>>();
        // Check the public handles before consulting private native state.
        // Candidates and their journals never leave this call or enter storage.
        let can_submit = if offered
            .validate_response(&self.command, self.viewer_seat_id, &roster, &[])
            .is_err()
        {
            false
        } else {
            match scope.propose(&self.command) {
                Ok(_) => true,
                Err(error) if error.probe_unavailable() => return Err(error),
                Err(error) => match error.native_error() {
                    Some(GameError::Effect(
                        EffectError::InvalidCastResource
                        | EffectError::Combat(
                            CombatError::DuplicateAttacker
                            | CombatError::IllegalAttacker
                            | CombatError::IllegalDefender
                            | CombatError::DuplicateBlocker
                            | CombatError::IllegalBlocker
                            | CombatError::IllegalBlockTarget,
                        ),
                    )) => false,
                    // An interrupted or unsupported evaluation is not a
                    // legality ruling. Ask the client to refresh or retry.
                    _ => return Ok(None),
                },
            }
        };
        Ok(Some(Confirmation {
            basis: snapshot.basis.clone(),
            viewer_seat_id: self.viewer_seat_id,
            request_id: self.command.request_id,
            decision: decision.clone(),
            can_submit,
        }))
    }
}

pub(in crate::api) async fn read(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, page) = match native_delivery_routes::parse::<Query>(path, request, |q, game| {
        q.valid(game)
    })
    .await
    {
        Ok(parsed) => parsed,
        Err(response) => return *response,
    };
    let view = PlayerViewRequest {
        game_id: page.command.basis.game_id,
        context_id: page.command.basis.context_id,
    };
    participant(state, token, view, Some(Page::Combat(page))).await
}

#[cfg(test)]
pub(crate) fn probe_test(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    body: serde_json::Value,
) -> Option<serde_json::Value> {
    let request: Query = serde_json::from_value(body).ok()?;
    if !request.valid(snapshot.basis.game_id) {
        return None;
    }
    serde_json::to_value(request.resolve(snapshot, scope).ok()??).ok()
}
