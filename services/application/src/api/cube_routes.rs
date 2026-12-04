//! Authenticated HTTP routes for Spellwake First-Class Cubes:
//! CRUD, revision sealing, CubeCobra import/export, and scoped Open Cube custom-card reads.

use super::*;
use crate::cubes::{CubeCardEntry, CubeRules, export_cubecobra_list, validate_cube_for_event};

const MAX_CUBE_BODY_BYTES: usize = 512 * 1024;
const MAX_CUBECOBRA_TEXT_BYTES: usize = 256 * 1024;

fn relay_cube_rpc(
    result: Result<ApiResponse<Value>, ActorError>,
    not_found_keys: &[&str],
    success_status: StatusCode,
) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => {
            (success_status, Json(ApiResponse::Success { data })).into_response()
        }
        Ok(ApiResponse::Fail { data }) => {
            if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") {
                return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
            }
            if data.len() == 1
                && not_found_keys
                    .iter()
                    .any(|key| data.get(*key).is_some_and(|v| v.contains("unavailable")))
            {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ApiResponse::<Value>::Fail { data }),
                )
                    .into_response();
            }
            (
                StatusCode::CONFLICT,
                Json(ApiResponse::<Value>::Fail { data }),
            )
                .into_response()
        }
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(error) => actor_error(error),
    }
}

#[allow(
    clippy::result_large_err,
    reason = "Return the existing Axum rejection directly so route handlers preserve its response."
)]
async fn parse_cube_body<T: serde::de::DeserializeOwned>(
    request: Request,
    max_bytes: usize,
) -> Result<(String, T), Response> {
    if request.uri().query().is_some() {
        return Err(fail(StatusCode::BAD_REQUEST, "query", "unsupported"));
    }
    let token = bearer(request.headers()).map_err(actor_error)?;
    if !is_json_content_type(request.headers()) {
        return Err(fail(StatusCode::BAD_REQUEST, "body", "json_required"));
    }
    let bytes = to_bytes(request.into_body(), max_bytes)
        .await
        .map_err(|_| fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"))?;
    let parsed: T =
        parse_object(&bytes).map_err(|_| fail(StatusCode::BAD_REQUEST, "body", "invalid"))?;
    Ok((token, parsed))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ListCubesQuery {
    mode: Option<String>,
}

/// `GET /v1/cubes`: list authenticated user's cubes (optionally filtered by `?mode=open|collection`).
pub(super) async fn list(
    State(state): State<ApiState>,
    query: Result<Query<ListCubesQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    let Query(query) = match query {
        Ok(q) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    if let Some(ref mode) = query.mode
        && !matches!(mode.as_str(), "open" | "collection")
    {
        return fail(StatusCode::BAD_REQUEST, "mode", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_cube_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "read_my_cubes", &json!({ "p_mode": query.mode }))
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateCubeBody {
    mode: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    is_commander_cube: bool,
}

/// `POST /v1/cubes`: create a new Cube and initial sealed empty revision.
pub(super) async fn create(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input): (String, CreateCubeBody) = match parse_cube_body(request, 8 * 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if !matches!(input.mode.as_str(), "open" | "collection") {
        return fail(StatusCode::BAD_REQUEST, "mode", "invalid");
    }
    let clean_name = input.name.trim();
    if clean_name.is_empty() || clean_name.len() > 128 {
        return fail(StatusCode::BAD_REQUEST, "name", "invalid");
    }
    state
        .blocking(move |config| {
            relay_cube_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "create_cube",
                        &json!({
                            "p_mode": input.mode,
                            "p_name": input.name,
                            "p_description": input.description,
                            "p_is_commander_cube": input.is_commander_cube,
                        }),
                    )
                }),
                &[],
                StatusCode::CREATED,
            )
        })
        .await
}

/// `GET /v1/cubes/{cube}`: read one owned Cube with its current revision entries and rules.
pub(super) async fn detail(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let cube_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "cube", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let client = match config.actor() {
                Ok(c) => c,
                Err(e) => return actor_error(e),
            };
            let cubes = match client.authenticated_table_get(
                &token,
                &format!(
                    "/rest/v1/cube?id=eq.{cube_id}&archived_at=is.null&select=id,mode,name,description,face_definition_id,face_custom_card_revision_id,current_revision_id,default_draft_method,default_pack_count,default_pack_size,default_picks_per_pass,default_burns_per_pass,collation_mode,collation_slots,is_commander_cube,min_deck_size,starting_life,unlimited_basic_lands,created_at,updated_at"
                ),
            ) {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            let Some(cube_row) = cubes.as_array().and_then(|arr| arr.first()).cloned() else {
                return fail(StatusCode::NOT_FOUND, "cube", "unavailable");
            };
            let revision_id = cube_row
                .get("current_revision_id")
                .and_then(Value::as_str)
                .map(|raw| Uuid::parse_str(raw))
                .transpose();
            let revision_id = match revision_id {
                Ok(id) => id,
                Err(_) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "cube", "unavailable"),
            };
            let (entries, custom_entries, revision) = if let Some(rev_id) = revision_id {
                let entries = match client.authenticated_table_get(
                    &token,
                    &format!(
                        "/rest/v1/cube_entry?revision_id=eq.{rev_id}&select=id,definition_id,printing_id,quantity,tags"
                    ),
                ) {
                    Ok(v) => v,
                    Err(e) => return actor_error(e),
                };
                let custom_entries = match client.authenticated_table_get(
                    &token,
                    &format!(
                        "/rest/v1/cube_custom_entry?revision_id=eq.{rev_id}&select=custom_card_revision_id,quantity,tags"
                    ),
                ) {
                    Ok(v) => v,
                    Err(e) => return actor_error(e),
                };
                let rev = match client.authenticated_table_get(
                    &token,
                    &format!(
                        "/rest/v1/cube_revision?id=eq.{rev_id}&select=id,revision_number,card_count,has_custom_cards,list_sha256,rules_snapshot,sealed_at"
                    ),
                ) {
                    Ok(v) => v
                        .as_array()
                        .and_then(|arr| arr.first())
                        .cloned()
                        .unwrap_or(Value::Null),
                    Err(e) => return actor_error(e),
                };
                (entries, custom_entries, rev)
            } else {
                (json!([]), json!([]), Value::Null)
            };
            success(json!({
                "cube": cube_row,
                "revision": revision,
                "entries": entries,
                "customEntries": custom_entries,
            }))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveCubeRevisionBody {
    entries: Value,
    #[serde(default = "default_empty_array")]
    custom_entries: Value,
    #[serde(default)]
    rules: Option<CubeRules>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    face_definition_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    face_custom_card_revision_id: Option<Uuid>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

fn default_empty_array() -> Value {
    json!([])
}

/// `POST /v1/cubes/{cube}/revisions`: seal a new immutable revision of an owned Cube.
pub(super) async fn save_revision(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let cube_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "cube", "invalid"),
    };
    let (token, input): (String, SaveCubeRevisionBody) =
        match parse_cube_body(request, MAX_CUBE_BODY_BYTES).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    if !input.entries.is_array() || !input.custom_entries.is_array() {
        return fail(StatusCode::BAD_REQUEST, "entries", "invalid");
    }
    let rules_json = match input.rules {
        Some(ref r) => match serde_json::to_value(r) {
            Ok(v) => Some(v),
            Err(_) => return fail(StatusCode::BAD_REQUEST, "rules", "invalid"),
        },
        None => None,
    };
    state
        .blocking(move |config| {
            relay_cube_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "save_cube_revision",
                        &json!({
                            "p_cube_id": cube_id,
                            "p_entries": input.entries,
                            "p_custom_entries": input.custom_entries,
                            "p_rules": rules_json,
                            "p_face_definition_id": input.face_definition_id,
                            "p_face_custom_card_revision_id": input.face_custom_card_revision_id,
                            "p_name": input.name,
                            "p_description": input.description,
                        }),
                    )
                }),
                &["cube"],
                StatusCode::CREATED,
            )
        })
        .await
}

/// `DELETE /v1/cubes/{cube}`: soft-archive an owned Cube.
pub(super) async fn archive(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let cube_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "cube", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_cube_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "archive_cube", &json!({ "p_cube_id": cube_id }))
                }),
                &["cube"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportCubeCobraBody {
    text: String,
    #[serde(default)]
    validate_rules: Option<CubeRules>,
    #[serde(default)]
    seat_count: Option<usize>,
}

/// `POST /v1/cubes/import-cubecobra`: parse CubeCobra plain-text or CSV export into normalized card entries
/// and optionally validate pack/collation math for a target seat count.
pub(super) async fn import_cubecobra(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input): (String, ImportCubeCobraBody) =
        match parse_cube_body(request, MAX_CUBECOBRA_TEXT_BYTES).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let parsed = parse_cubecobra_payload(&input.text);
            if parsed.is_empty() {
                return fail(StatusCode::BAD_REQUEST, "text", "empty_cube_list");
            }
            let total_cards: usize = parsed.iter().map(|e| usize::from(e.quantity)).sum();
            let validation_error = input.validate_rules.as_ref().and_then(|rules| {
                validate_cube_for_event(&parsed, rules, input.seat_count.unwrap_or(8))
                    .err()
                    .map(|e| e.to_string())
            });
            success(json!({
                "entries": parsed,
                "totalCards": total_cards,
                "playable": total_cards >= crate::cubes::MIN_PLAYABLE_CUBE_CARDS,
                "validationError": validation_error,
            }))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExportCubeCobraBody {
    entries: Vec<CubeCardEntry>,
}

/// `POST /v1/cubes/export-cubecobra`: export Cube entries in clean CubeCobra plain-text format.
pub(super) async fn export_cubecobra(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input): (String, ExportCubeCobraBody) =
        match parse_cube_body(request, MAX_CUBE_BODY_BYTES).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let text = export_cubecobra_list(&input.entries);
            success(json!({ "text": text }))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ScopedCustomCardsQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    event_id: Option<Uuid>,
}

/// `GET /v1/cubes/revisions/{revision}/custom-cards`: scoped Open Play Cube custom-card read.
/// Allowed for the Cube owner or an authenticated seated participant in an event using this revision.
pub(super) async fn revision_custom_cards(
    State(state): State<ApiState>,
    path: IdentifierPath,
    query: Result<Query<ScopedCustomCardsQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    let Query(query) = match query {
        Ok(q) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let revision_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "revision", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let client = match config.actor() {
                Ok(c) => c,
                Err(e) => return actor_error(e),
            };
            let actor = match client.resolve(&token) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let account_id = account.id;

            // Verify caller is either the cube owner (RLS returns the revision) or a seated
            // participant / host of an event referencing this exact sealed cube_revision_id.
            let owns_revision = client
                .authenticated_table_get(
                    &token,
                    &format!("/rest/v1/cube_revision?id=eq.{revision_id}&select=id"),
                )
                .ok()
                .and_then(|v| v.as_array().map(|a| !a.is_empty()))
                .unwrap_or(false);

            let in_event_with_revision = if owns_revision {
                true
            } else if let Some(ev_id) = query.event_id {
                let event_row = client
                    .authenticated_table_get(
                        &token,
                        &format!(
                            "/rest/v1/event?id=eq.{ev_id}&cube_revision_id=eq.{revision_id}&select=id,host_account_id"
                        ),
                    )
                    .ok()
                    .and_then(|v| v.as_array().and_then(|a| a.first()).cloned());
                if let Some(ev) = event_row {
                    let is_host = ev
                        .get("host_account_id")
                        .and_then(Value::as_str)
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .is_some_and(|host_id| host_id == account_id);
                    if is_host {
                        true
                    } else {
                        client
                            .authenticated_table_get(
                                &token,
                                &format!(
                                    "/rest/v1/event_participant?event_id=eq.{ev_id}&account_id=eq.{account_id}&select=id"
                                ),
                            )
                            .ok()
                            .and_then(|v| v.as_array().map(|a| !a.is_empty()))
                            .unwrap_or(false)
                    }
                } else {
                    false
                }
            } else {
                false
            };

            if !in_event_with_revision {
                return fail(StatusCode::FORBIDDEN, "cube", "forbidden");
            }

            let backend = match BackendConfig::new(&config.base, &config.secret_key)
                .and_then(|cfg| BackendClient::new(cfg, "spellwake-cubes", Duration::from_secs(30)))
            {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let outcome: Result<ApiResponse<Value>, _> = backend.rpc(
                "read_sealed_open_cube_custom_cards",
                &json!({ "p_cube_revision_id": revision_id }),
            );
            match outcome {
                Ok(api_resp) => relay_cube_rpc(Ok(api_resp), &["cube"], StatusCode::OK),
                Err(_) => unavailable(),
            }
        })
        .await
}

/// Parse CubeCobra plain-text (one card per line, optional leading `2x ` / `2 ` quantity,
/// optional `#tag` suffixes) or simple CSV (`name,...`) into deduplicated `CubeCardEntry` items.
fn parse_cubecobra_payload(raw: &str) -> Vec<CubeCardEntry> {
    let mut map: BTreeMap<String, (String, u16, BTreeMap<String, ()>)> = BTreeMap::new();
    for (idx, raw_line) in raw.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        // Skip CubeCobra CSV header line if present.
        if idx == 0 && trimmed.to_ascii_lowercase().starts_with("name,") {
            continue;
        }
        let mut working = trimmed;
        let mut tags: Vec<String> = Vec::new();
        if let Some((before_csv, _rest)) = working.split_once(',') {
            // CSV row: first column is card name (possibly quoted).
            working = before_csv.trim().trim_matches('"');
        } else {
            // Plain text line: extract inline `#tag` tokens if present.
            let mut name_parts = Vec::new();
            for token in working.split_whitespace() {
                if let Some(tag) = token.strip_prefix('#') {
                    let clean_tag = tag.trim().to_ascii_lowercase();
                    if !clean_tag.is_empty() && clean_tag.len() <= 32 {
                        tags.push(clean_tag);
                    }
                } else {
                    name_parts.push(token);
                }
            }
            if name_parts.is_empty() {
                continue;
            }
            let joined = name_parts.join(" ");
            let (qty, card_name) = parse_leading_quantity(&joined);
            let clean_name = card_name.trim();
            if clean_name.is_empty() {
                continue;
            }
            let key = clean_name.to_ascii_lowercase();
            let entry = map
                .entry(key)
                .or_insert_with(|| (clean_name.to_owned(), 0, BTreeMap::new()));
            entry.1 = entry.1.saturating_add(qty).min(99);
            for t in tags {
                entry.2.insert(t, ());
            }
            continue;
        }
        let (qty, card_name) = parse_leading_quantity(working);
        let clean_name = card_name.trim();
        if clean_name.is_empty() {
            continue;
        }
        let key = clean_name.to_ascii_lowercase();
        let entry = map
            .entry(key)
            .or_insert_with(|| (clean_name.to_owned(), 0, BTreeMap::new()));
        entry.1 = entry.1.saturating_add(qty).min(99);
    }

    map.into_iter()
        .enumerate()
        .map(|(i, (_key, (name, quantity, tag_map)))| CubeCardEntry {
            card_id: format!("import-{i}"),
            name,
            quantity: quantity.max(1),
            tags: tag_map.into_keys().collect(),
        })
        .collect()
}

fn parse_leading_quantity(line: &str) -> (u16, &str) {
    let mut parts = line.splitn(2, char::is_whitespace);
    let Some(first) = parts.next() else {
        return (1, line);
    };
    let Some(rest) = parts.next() else {
        return (1, line);
    };
    let digits = first
        .strip_suffix('x')
        .or_else(|| first.strip_suffix('X'))
        .unwrap_or(first);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(qty) = digits.parse::<u16>()
            && (1..=99).contains(&qty)
        {
            return (qty, rest.trim());
        }
    }
    (1, line)
}
