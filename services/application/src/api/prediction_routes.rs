//! Original-bearer public terms and caller-owned orders/positions.
use super::{command_routes::private, economy_routes::projection, *};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommitmentQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    market_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
pub(super) async fn market(
    State(state): State<ApiState>,
    market: IdentifierPath,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let market = match identifier(market) {
        Ok(id) => id,
        Err(_) => return private(fail(StatusCode::BAD_REQUEST, "market", "invalid")),
    };
    if request.uri().query().is_some() {
        return private(fail(StatusCode::BAD_REQUEST, "query", "unsupported"));
    }
    state
        .blocking(move |config| {
            projection(
                config
                    .actor()
                    .and_then(|client| client.prediction_market(&token, market)),
                Some("market"),
            )
        })
        .await
}
pub(super) async fn markets(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let query = match Query::<PageQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        _ => return private(fail(StatusCode::BAD_REQUEST, "query", "invalid")),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|id| id.is_nil()) {
        return private(fail(StatusCode::BAD_REQUEST, "query", "invalid"));
    }
    state
        .blocking(move |config| {
            projection(
                config
                    .actor()
                    .and_then(|client| client.prediction_markets(&token, query.after, limit)),
                None,
            )
        })
        .await
}
pub(super) async fn orders(State(state): State<ApiState>, request: Request) -> Response {
    commitments(state, request, false).await
}
pub(super) async fn positions(State(state): State<ApiState>, request: Request) -> Response {
    commitments(state, request, true).await
}
async fn commitments(state: ApiState, request: Request, positions: bool) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let query = match Query::<CommitmentQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        _ => return private(fail(StatusCode::BAD_REQUEST, "query", "invalid")),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
        || query.market_id.is_some_and(|id| id.is_nil())
    {
        return private(fail(StatusCode::BAD_REQUEST, "query", "invalid"));
    }
    state
        .blocking(move |config| {
            if positions {
                projection(
                    config.actor().and_then(|client| {
                        client.prediction_positions(&token, query.market_id, query.after, limit)
                    }),
                    None,
                )
            } else {
                projection(
                    config.actor().and_then(|client| {
                        client.prediction_orders(&token, query.market_id, query.after, limit)
                    }),
                    None,
                )
            }
        })
        .await
}

pub(super) async fn publication_source(
    State(state): State<ApiState>,
    printing: IdentifierPath,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let printing = match identifier(printing) {
        Ok(id) => id,
        Err(_) => return private(fail(StatusCode::BAD_REQUEST, "printing", "invalid")),
    };
    if request.uri().query().is_some() {
        return private(fail(StatusCode::BAD_REQUEST, "query", "unsupported"));
    }
    state
        .blocking(move |config| {
            source_projection(
                config
                    .actor()
                    .and_then(|client| client.prediction_publication_source(&token, printing)),
            )
        })
        .await
}

/// Preparation only extracts from an already accepted retained source; it never acquires a feed.
pub(super) async fn prepare_source(
    State(state): State<ApiState>,
    printing: IdentifierPath,
    request: Request,
) -> Response {
    private(prepare_source_inner(state, printing, request).await)
}
async fn prepare_source_inner(
    state: ApiState,
    printing: IdentifierPath,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    let printing = match identifier(printing) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "printing", "invalid"),
    };
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), 64).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if !matches!(serde_json::from_slice::<Value>(&bytes), Ok(Value::Object(ref map)) if map.is_empty())
    {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    }
    let permit = match tokio::time::timeout(
        Duration::from_millis(50),
        state.permits.clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        _ => return unavailable(),
    };
    let config = state.config.clone();
    // Keep admission owned by each blocking operation, then release before external Temporal gRPC.
    let resolved = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let basis = config
            .actor()
            .and_then(|client| client.prediction_probe_basis(&token, printing));
        (config, token, basis)
    })
    .await;
    let (config, token, basis) = match resolved {
        Ok((config, token, Ok(ApiResponse::Success { data }))) => (config, token, data),
        Ok((_, _, other)) => return source_projection(other),
        Err(_) => return unavailable(),
    };
    let prepared = if let Some(runtime) = config.temporal.clone() {
        let prepared = match runtime.connect("spellwake-api-price-probe").await {
            Ok(client) => crate::price_workflow::probe::ensure_probe(&client, basis.input()).await,
            Err(_) => return unavailable(),
        };
        match prepared {
            Ok(status) => status,
            Err(_) => return unavailable(),
        }
    } else {
        let probe_config = config.clone();
        let slot = basis.basis.slot;
        let external_id = basis.basis.external_printing_id;
        match tokio::task::spawn_blocking(move || {
            prepare_live_scryfall_probe(&probe_config, slot, external_id)
        })
        .await
        {
            Ok(Ok(status)) => status,
            Ok(Err(_)) | Err(_) => return unavailable(),
        }
    };
    let revalidate_permit = match tokio::time::timeout(
        Duration::from_millis(50),
        state.permits.clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        _ => return unavailable(),
    };
    tokio::task::spawn_blocking(move || {
        let _permit = revalidate_permit;
        // Shared public source work can finish after logout; revalidate delivery authority.
        match config.actor().and_then(|client| client.resolve(&token)) {
            Ok(actor)
                if actor.account() == Some(basis.account_id)
                    && actor.state() == crate::actor::ActorState::Active =>
            {
                let code = if prepared == crate::price_workflow::probe::ProbeStatus::Requested {
                    StatusCode::ACCEPTED
                } else {
                    StatusCode::OK
                };
                (
                    code,
                    Json(ApiResponse::Success {
                        data: crate::prediction_publication::SourcePreparation {
                            account_id: basis.account_id,
                            printing_id: printing,
                            slot: basis.basis.slot,
                            state: prepared,
                        },
                    }),
                )
                    .into_response()
            }
            Ok(_) => fail(StatusCode::CONFLICT, "account", "unavailable"),
            Err(error) => actor_error(error),
        }
    })
    .await
    .unwrap_or_else(|_| unavailable())
}
/// Fetches the exact Scryfall card printing and records a daily price probe
/// via `service_role` when no Temporal price-probe worker is configured.
fn prepare_live_scryfall_probe(
    config: &ApiConfig,
    slot: chrono::NaiveDate,
    external_printing_id: Uuid,
) -> Result<crate::price_workflow::probe::ProbeStatus, &'static str> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("Spellwake/1.0")
        .build()
        .map_err(|_| "http client build failed")?;
    let url = format!("https://api.scryfall.com/cards/{external_printing_id}");
    let response = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|_| "scryfall request failed")?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(crate::price_workflow::probe::ProbeStatus::Unavailable);
    }
    if !response.status().is_success() {
        return Err("scryfall upstream error");
    }
    let card: Value = response.json().map_err(|_| "scryfall json invalid")?;
    if card.get("object").and_then(Value::as_str) != Some("card") {
        return Ok(crate::price_workflow::probe::ProbeStatus::Unavailable);
    }
    let minimal_card = json!({
        "object": "card",
        "id": external_printing_id.to_string(),
        "finishes": card.get("finishes").cloned().unwrap_or_else(|| json!([])),
        "prices": card.get("prices").cloned().unwrap_or_else(|| json!({})),
    });
    let backend = BackendConfig::new(&config.base, &config.secret_key)
        .and_then(|cfg| BackendClient::new(cfg, "spellwake-price-probe", Duration::from_secs(15)))
        .map_err(|_| "backend client failed")?;
    let _probe_id: Uuid = backend
        .rpc(
            "record_live_scryfall_price_probe",
            &json!({
                "p_slot": slot.to_string(),
                "p_card": minimal_card,
            }),
        )
        .map_err(|_| "record live price probe failed")?;
    Ok(crate::price_workflow::probe::ProbeStatus::Completed)
}

fn source_projection<T: Serialize>(result: Result<ApiResponse<T>, ActorError>) -> Response {
    match result {
        Ok(ApiResponse::Fail { data }) if data.get("price").is_some_and(|v| v == "unavailable") => {
            private(fail(StatusCode::CONFLICT, "price", "unavailable"))
        }
        other => projection(other, Some("printing")),
    }
}
