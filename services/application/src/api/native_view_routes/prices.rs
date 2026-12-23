//! Price pages use the same authenticated, immutable view as target pages.
use super::{
    ApiState, IdentifierPath, Page, Request, Response, State, native_delivery_routes, participant,
};
use crate::{
    native_game::{
        NativeBridgeError, NativeScope,
        legal_surface::{LegalActionSurface, prices},
    },
    player_wire::{PlayerBasis, PlayerHandle, PlayerSnapshot, PlayerViewRequest},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Selection {
    source: PlayerHandle,
    cursor: Option<prices::Position>,
}

impl Selection {
    pub(super) fn resolve(
        &self,
        surface: &LegalActionSurface,
        scope: &NativeScope<'_>,
        snapshot: &PlayerSnapshot,
    ) -> Result<Option<prices::Resolved>, NativeBridgeError> {
        prices::resolve(surface, scope, snapshot, &self.source, self.cursor.as_ref())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Query {
    basis: PlayerBasis,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    viewer_seat_id: Uuid,
    selection: Selection,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResultPage {
    basis: PlayerBasis,
    viewer_seat_id: Uuid,
    source: PlayerHandle,
    from: Option<prices::Position>,
    #[serde(flatten)]
    page: prices::Page,
}

impl Query {
    pub(super) fn resolve(
        &self,
        surface: &LegalActionSurface,
        scope: &NativeScope<'_>,
        snapshot: &PlayerSnapshot,
    ) -> Result<Option<ResultPage>, NativeBridgeError> {
        if self.basis != snapshot.basis || self.viewer_seat_id != snapshot.viewer_seat_id {
            return Ok(None);
        }
        Ok(self
            .selection
            .resolve(surface, scope, snapshot)?
            .map(|result| ResultPage {
                basis: self.basis.clone(),
                viewer_seat_id: self.viewer_seat_id,
                source: self.selection.source.clone(),
                from: self.selection.cursor.clone(),
                page: result.page,
            }))
    }
}

pub(in crate::api) async fn read(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, page) = match native_delivery_routes::parse::<Query>(path, request, |q, game| {
        q.basis.game_id == game
            && PlayerViewRequest {
                game_id: game,
                context_id: q.basis.context_id,
            }
            .validate()
            .is_ok()
    })
    .await
    {
        Ok(parsed) => parsed,
        Err(response) => return *response,
    };
    let view = PlayerViewRequest {
        game_id: page.basis.game_id,
        context_id: page.basis.context_id,
    };
    participant(state, token, view, Some(Page::Prices(page))).await
}
