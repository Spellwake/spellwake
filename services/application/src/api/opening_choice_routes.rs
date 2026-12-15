//! Authenticated pre-opening observation and immutable play/draw selection.
use super::*;

use crate::opening_choice::{OpeningChoice, Selection};

pub(super) async fn handle(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, intent) =
        match native_delivery_routes::parse::<OpeningChoice>(path, request, |body, game| {
            body.game_id == game && body.valid()
        })
        .await
        {
            Ok(input) => input,
            Err(response) => return *response,
        };
    state.blocking(move |config| {
        let actor = match config.actor().and_then(|client| client.resolve(&token)) {
            Ok(actor) => actor,
            Err(error) => return actor_error(error),
        };
        let backend = match BackendConfig::new(&config.base,&config.secret_key)
            .and_then(|config| BackendClient::new(config,"spellwake-opening-choice",Duration::from_secs(60))) {
            Ok(backend) => backend, Err(_) => return unavailable(),
        };
        match backend.rpc_object::<ApiResponse<Selection>>("native_opening_human_choice",&json!({
            "p_subject":actor.subject(),"p_session":actor.session(),"p_game":intent.game_id,"p_play_first":intent.play_first,"p_prior_chooser":intent.prior_chooser_seat_id,"p_first_seat":intent.first_seat_id
        })) {
            Ok(ApiResponse::Success { data }) if data.matches(intent.game_id) => {
                if let Some(runtime) = &config.native_views {
                    // Open the reserved game immediately so neither host nor guests wait for
                    // an extra `/start` poll cycle or become stuck if the host disconnects.
                    let opened = if let Some(commander) = &config.commander_admission {
                        match crate::native_game::open_commander_game_with_runtime(
                            backend.clone(),
                            runtime,
                            commander,
                            intent.game_id,
                        ) {
                            Ok(outcome) => {
                                tracing::info!(
                                    game_id = %intent.game_id,
                                    ?outcome,
                                    "commander opening triggered from opening-choice"
                                );
                                true
                            }
                            Err(err) => {
                                tracing::debug!(
                                    game_id = %intent.game_id,
                                    ?err,
                                    "commander immediate opening skipped or deferred"
                                );
                                false
                            }
                        }
                    } else {
                        false
                    };
                    if !opened
                        && let (Some(manifest), Some(owner)) =
                            (&config.admission, &config.native_host_owner)
                        && let Err(err) = crate::native_game::open_qualified_game_with_runtime(
                            backend.clone(),
                            runtime,
                            manifest,
                            owner,
                            intent.game_id,
                        )
                    {
                        tracing::warn!(
                            game_id = %intent.game_id,
                            ?err,
                            "qualified immediate opening deferred"
                        );
                    }
                    runtime.notify_game(intent.game_id, 0);
                }
                native_delivery_routes::bounded_success(data)
            }
            Ok(ApiResponse::Fail { data }) if data.len()==1 && data.get("choice").is_some_and(|s|s=="already selected") =>
                fail(StatusCode::CONFLICT,"choice","already selected"),
            Ok(ApiResponse::Fail { data }) if data.len()==1 && data.get("game").is_some_and(|s|s=="unavailable") =>
                fail(StatusCode::NOT_FOUND,"game","unavailable"),
            Ok(ApiResponse::Fail {data}) if data.len()==1 && data.get("session").is_some_and(|s|s=="unauthorized") => fail(StatusCode::UNAUTHORIZED,"session","unauthorized"),
            Ok(ApiResponse::Fail {data}) if data.len()==1 && data.get("choice").is_some_and(|s|s=="confirm previous chooser") => fail(StatusCode::CONFLICT,"choice","confirm previous chooser"),
            Ok(ApiResponse::Fail {data}) if data.len()==1 && data.get("choice").is_some_and(|s|s=="invalid selection") => fail(StatusCode::BAD_REQUEST,"choice","invalid selection"),
            _ => unavailable(),
        }
    }).await
}
