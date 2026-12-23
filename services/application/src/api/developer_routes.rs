//! Catalogue access for local debug games. Mutations use the ordinary human command route.
use super::*;
use crate::{
    native_game::{NativeGameRuntime, NativeHumanAccessOutcome, NativeSourceRepository},
    player_wire::DeveloperChange,
};

fn local_developer_stack(bind: SocketAddr, base: &str, issuer: &str) -> bool {
    if !bind.ip().is_loopback() {
        return false;
    }
    match (base.trim_end_matches('/'), issuer.trim_end_matches('/')) {
        ("http://127.0.0.1:55431", "http://127.0.0.1:55431/auth/v1") => true,
        #[cfg(feature = "isolated-browser-tests")]
        ("http://127.0.0.1:47481", "http://127.0.0.1:47481/auth/v1") => {
            bind == SocketAddr::from(([127, 0, 0, 1], 18109))
        }
        _ => false,
    }
}

#[test]
fn isolated_browser_stack_requires_a_matching_local_listener_and_issuer() {
    let local = SocketAddr::from(([127, 0, 0, 1], 18109));
    let public = SocketAddr::from(([0, 0, 0, 0], 18109));
    let base = "http://127.0.0.1:47481";
    let issuer = "http://127.0.0.1:47481/auth/v1";
    let standard = "http://127.0.0.1:55431";
    let standard_issuer = "http://127.0.0.1:55431/auth/v1";
    assert!(local_developer_stack(local, standard, standard_issuer));
    assert_eq!(
        local_developer_stack(local, base, issuer),
        cfg!(feature = "isolated-browser-tests")
    );
    assert!(!local_developer_stack(public, standard, standard_issuer));
    assert!(!local_developer_stack(public, base, issuer));
    assert!(!local_developer_stack(local, base, standard_issuer));
    assert!(!local_developer_stack(local, standard, issuer));
    assert!(!local_developer_stack(
        SocketAddr::from(([127, 0, 0, 1], 58080)),
        base,
        issuer,
    ));
}

impl ApiConfig {
    /// Enable adjustments only on the actual loopback listener and the local Supabase stack.
    #[must_use]
    pub fn with_local_developer_tools(mut self, bind: SocketAddr) -> Self {
        self.developer_tools = local_developer_stack(bind, &self.base, &self.issuer)
            && self.native_views.is_some()
            && self.native_host_owner.is_some();
        self
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Search {
    context_id: Uuid,
    query: String,
    random: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Card {
    name: String,
    #[serde(skip_serializing)]
    oracle_ref: String,
    definition_id: Uuid,
    printing_id: Uuid,
}

fn cards(
    backend: &BackendClient,
    runtime: &NativeGameRuntime,
    game: Uuid,
    actor: &RequestActor,
    query: &str,
    random: bool,
    exact: Option<(Uuid, Uuid)>,
) -> Result<Option<Vec<Card>>, crate::backend::BackendError> {
    let Some(account) = actor.account() else {
        return Ok(None);
    };
    let results: Option<Vec<Card>> = backend.rpc(
        "local_developer_cards",
        &json!({
            "p_game": game, "p_account": account, "p_query": query, "p_random": random,
            "p_definition": exact.map(|pair| pair.0), "p_printing": exact.map(|pair| pair.1),
        }),
    )?;
    Ok(results.map(|cards| {
        cards
            .into_iter()
            .filter(|card| {
                runtime
                    .admission_programs()
                    .developer_card(&card.name, &card.oracle_ref)
            })
            .take(if random { 1 } else { 8 })
            .collect()
    }))
}

pub(super) fn permitted(
    backend: &BackendClient,
    runtime: &NativeGameRuntime,
    game: Uuid,
    actor: &RequestActor,
    change: &DeveloperChange,
) -> Result<bool, crate::backend::BackendError> {
    if let DeveloperChange::GiveCard {
        name,
        definition_id,
        printing_id,
    } = change
    {
        Ok(cards(
            backend,
            runtime,
            game,
            actor,
            name,
            false,
            Some((*definition_id, *printing_id)),
        )?
        .is_some_and(|list| {
            list.iter().any(|card| {
                card.name == *name
                    && card.definition_id == *definition_id
                    && card.printing_id == *printing_id
            })
        }))
    } else {
        Ok(cards(backend, runtime, game, actor, "", false, None)?.is_some())
    }
}

pub(super) async fn search(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let Ok(game) = identifier(path) else {
        return fail(StatusCode::BAD_REQUEST, "game", "invalid");
    };
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    if !is_json_content_type(request.headers()) || request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    }
    let Some(search) = to_bytes(request.into_body(), 2048)
        .await
        .ok()
        .and_then(|bytes| parse_object::<Search>(&bytes).ok())
        .filter(|s| s.query.len() <= 300 && (!s.random || s.query.is_empty()))
    else {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|client| client.resolve(&token)) {
                Ok(actor) => actor,
                Err(error) => return actor_error(error),
            };
            let Some(runtime) = config.native_views.as_ref() else {
                return unavailable();
            };
            let Ok(backend) = BackendConfig::new(&config.base, &config.secret_key).and_then(|c| {
                BackendClient::new(c, "spellwake-local-tools", Duration::from_secs(10))
            }) else {
                return unavailable();
            };
            let repository = NativeSourceRepository::new(backend.clone());
            match repository.human_access(&actor, game, search.context_id) {
                Ok(NativeHumanAccessOutcome::Granted(access)) if access.active() => {}
                Err(_) => return unavailable(),
                _ => return fail(StatusCode::NOT_FOUND, "game", "unavailable"),
            }
            match cards(
                &backend,
                runtime,
                game,
                &actor,
                search.query.trim(),
                search.random,
                None,
            ) {
                Ok(Some(cards)) => success(json!({ "cards": cards })),
                Err(_) => unavailable(),
                Ok(None) => fail(StatusCode::FORBIDDEN, "action", "not permitted"),
            }
        })
        .await
}
