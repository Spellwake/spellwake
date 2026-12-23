//! Reprice an offered mana activation before the player selects output colours.
use super::{
    ApiState, IdentifierPath, Page, Request, Response, State, native_delivery_routes, participant,
};
use crate::{
    native_game::{NativeScope, legal_surface::quote_mana_output},
    player_wire::{
        PlayerAction, PlayerActionOffer, PlayerBasis, PlayerCommand, PlayerSnapshot,
        PlayerViewRequest,
    },
};
use serde::{Deserialize, Serialize};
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
pub(super) struct Quote {
    basis: PlayerBasis,
    viewer_seat_id: Uuid,
    request_id: Uuid,
    offer: PlayerActionOffer,
}

impl Query {
    fn valid(&self, game: Uuid) -> bool {
        self.command.basis.game_id == game
            && self.command.validate().is_ok()
            && matches!(
                &self.command.action,
                PlayerAction::ActivateManaWithPayment { .. }
                    | PlayerAction::ActivateManaWithCostObjects { .. }
            )
    }

    pub(super) fn resolve(
        &self,
        snapshot: &PlayerSnapshot,
        scope: &NativeScope<'_>,
    ) -> Result<Option<Quote>, crate::native_game::NativeBridgeError> {
        let Some(offer) = quote_mana_output(scope, snapshot, self.viewer_seat_id, &self.command)?
        else {
            return Ok(None);
        };
        Ok(Some(Quote {
            basis: snapshot.basis.clone(),
            viewer_seat_id: self.viewer_seat_id,
            request_id: self.command.request_id,
            offer,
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
    participant(state, token, view, Some(Page::Mana(page))).await
}

#[cfg(test)]
pub(crate) fn mana_quote_test(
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
