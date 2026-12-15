//! Authenticated HTTP routes for Spellwake First-Class Cubes:
//! CRUD, revision sealing, CubeCobra import/export, and scoped Open Cube custom-card reads.

use super::*;
use crate::cubes::{
    CubeCardEntry, CubeRules, export_cubecobra_list,
    link_import::{CubeLinkError, CubeLinkSource, ResolveCubeLinkRequest, fetch_cube_link},
    validate_cube_for_event, validate_export_entries,
};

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
                    "/rest/v1/cube?id=eq.{cube_id}&archived_at=is.null&select=id,mode,name,description,face_definition_id,face_printing_id,face_custom_card_revision_id,current_revision_id,default_draft_method,default_pack_count,default_pack_size,default_picks_per_pass,default_burns_per_pass,collation_mode,collation_slots,is_commander_cube,min_deck_size,starting_life,unlimited_basic_lands,back_id,sleeve_id,dice_id,playmat_id,created_at,updated_at"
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
                .map(Uuid::parse_str)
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
    face_printing_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    face_custom_card_revision_id: Option<Uuid>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    appearance: Option<Value>,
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
                            "p_face_printing_id": input.face_printing_id,
                            "p_face_custom_card_revision_id": input.face_custom_card_revision_id,
                            "p_name": input.name,
                            "p_description": input.description,
                            "p_appearance": input.appearance,
                        }),
                    )
                }),
                &["cube"],
                StatusCode::CREATED,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DuplicateCubeBody {
    #[serde(default)]
    name: Option<String>,
}

/// `POST /v1/cubes/{cube}/duplicate`: duplicate an owned Cube and its current sealed revision.
pub(super) async fn duplicate(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let cube_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "cube", "invalid"),
    };
    let (token, input): (String, DuplicateCubeBody) = match parse_cube_body(request, 8 * 1024).await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if let Some(ref name) = input.name {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return fail(StatusCode::BAD_REQUEST, "name", "invalid");
        }
    }
    state
        .blocking(move |config| {
            relay_cube_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "duplicate_cube",
                        &json!({
                            "p_cube_id": cube_id,
                            "p_name": input.name,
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

/// `POST /v1/cubes/import/link`: resolve a public Cube Cobra URL into canonical Spellwake cube text.
pub(super) async fn resolve_link(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input): (String, ResolveCubeLinkRequest) =
        match parse_cube_body(request, 8192).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let source = match CubeLinkSource::parse(&input.url) {
        Ok(source) => source,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "url", "unsupported"),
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
            match fetch_cube_link(&source) {
                Ok(resolved) => success(resolved),
                Err(CubeLinkError::UnsupportedUrl) => {
                    fail(StatusCode::BAD_REQUEST, "url", "unsupported")
                }
                Err(CubeLinkError::NotFound) => fail(StatusCode::NOT_FOUND, "url", "not_found"),
                Err(CubeLinkError::TooLarge) => {
                    fail(StatusCode::UNPROCESSABLE_ENTITY, "url", "too_large")
                }
                Err(CubeLinkError::InvalidPayload) => {
                    fail(StatusCode::UNPROCESSABLE_ENTITY, "url", "invalid_cube")
                }
                Err(CubeLinkError::UpstreamUnavailable) => unavailable(),
            }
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
            if let Err(reason) = validate_export_entries(&input.entries) {
                return fail(StatusCode::BAD_REQUEST, "entries", reason);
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
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };

            // Verify caller is either the cube owner (RLS returns the revision) or a seated
            // participant / host of an event referencing this exact sealed cube_revision_id.
            let owns_revision = match client.authenticated_table_get(
                &token,
                &format!("/rest/v1/cube_revision?id=eq.{revision_id}&select=id"),
            ) {
                Ok(v) => v.as_array().is_some_and(|a| !a.is_empty()),
                Err(e) => return actor_error(e),
            };

            let in_event_with_revision = if owns_revision {
                true
            } else if let Some(ev_id) = query.event_id {
                let event_rows = match client.authenticated_table_get(
                    &token,
                    &format!(
                        "/rest/v1/event?id=eq.{ev_id}&cube_revision_id=eq.{revision_id}&select=id,host_account_id"
                    ),
                ) {
                    Ok(v) => v,
                    Err(e) => return actor_error(e),
                };
                let event_row = event_rows.as_array().and_then(|a| a.first()).cloned();
                if let Some(ev) = event_row {
                    let is_host = ev
                        .get("host_account_id")
                        .and_then(Value::as_str)
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .is_some_and(|host_id| host_id == account_id);
                    if is_host {
                        true
                    } else {
                        match client.authenticated_table_get(
                            &token,
                            &format!(
                                "/rest/v1/event_participant?event_id=eq.{ev_id}&account_id=eq.{account_id}&select=id"
                            ),
                        ) {
                            Ok(v) => v.as_array().is_some_and(|a| !a.is_empty()),
                            Err(e) => return actor_error(e),
                        }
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

/// Parse CubeCobra plain-text (bare names, `2x `/`2 ` quantities, `(SET) 123`,
/// `*F*`/`*E*` foil markers, `[tag]`/`#tag`/`^tag^` annotations, commas in card names)
/// or RFC-4180 CubeCobra CSV (`name,CMC,...,maybeboard,...,tags`) into deduplicated
/// `CubeCardEntry` items.
fn parse_cubecobra_payload(raw: &str) -> Vec<CubeCardEntry> {
    let cleaned = raw.trim_start_matches('\u{feff}');
    let csv_rows = parse_csv_rows(cleaned);
    if let Some(header) = detect_csv_header(&csv_rows) {
        return parse_cubecobra_csv(&csv_rows, &header);
    }
    parse_cubecobra_plain_text(cleaned)
}

struct CsvHeaderLayout {
    header_row_index: usize,
    name_col: usize,
    maybeboard_col: Option<usize>,
    board_col: Option<usize>,
    tags_col: Option<usize>,
    qty_col: Option<usize>,
}

fn detect_csv_header(rows: &[Vec<String>]) -> Option<CsvHeaderLayout> {
    for (idx, cols) in rows.iter().enumerate() {
        if cols.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if cols.len() < 2 {
            return None;
        }
        let lowered: Vec<String> = cols.iter().map(|c| c.trim().to_ascii_lowercase()).collect();
        let name_col = lowered
            .iter()
            .position(|c| matches!(c.as_str(), "name" | "card name" | "card"))?;
        // Require at least one recognized CubeCobra / card-list metadata column so
        // a plain-text card name with a comma ("Ragavan, Nimble Pilferer") never triggers CSV.
        let has_metadata_col = lowered.iter().any(|c| {
            matches!(
                c.as_str(),
                "cmc"
                    | "type"
                    | "color"
                    | "set"
                    | "collector number"
                    | "rarity"
                    | "finish"
                    | "board"
                    | "maybeboard"
                    | "tags"
                    | "quantity"
                    | "count"
                    | "status"
            )
        });
        if !has_metadata_col {
            return None;
        }
        let maybeboard_col = lowered.iter().position(|c| c == "maybeboard");
        let board_col = lowered.iter().position(|c| c == "board");
        let tags_col = lowered.iter().position(|c| c == "tags");
        let qty_col = lowered
            .iter()
            .position(|c| matches!(c.as_str(), "quantity" | "count" | "qty"));
        return Some(CsvHeaderLayout {
            header_row_index: idx,
            name_col,
            maybeboard_col,
            board_col,
            tags_col,
            qty_col,
        });
    }
    None
}

/// RFC-4180 CSV parser handling quoted fields containing commas, `""` escapes, and embedded newlines.
fn parse_csv_rows(src: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = src.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '"' if current.trim().is_empty() => {
                    current.clear();
                    in_quotes = true;
                }
                ',' => {
                    row.push(std::mem::take(&mut current));
                }
                '\n' => {
                    row.push(std::mem::take(&mut current));
                    if row.iter().any(|cell| !cell.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\r' => {}
                _ => current.push(ch),
            }
        }
    }
    if !current.is_empty() || !row.is_empty() {
        row.push(current);
        if row.iter().any(|cell| !cell.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn parse_cubecobra_csv(rows: &[Vec<String>], layout: &CsvHeaderLayout) -> Vec<CubeCardEntry> {
    let mut map: BTreeMap<String, (String, u16, BTreeMap<String, ()>)> = BTreeMap::new();
    for cols in rows.iter().skip(layout.header_row_index + 1) {
        if let Some(mb_idx) = layout.maybeboard_col
            && cols
                .get(mb_idx)
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        {
            continue;
        }
        if let Some(board_idx) = layout.board_col
            && cols.get(board_idx).is_some_and(|v| {
                let norm = v.trim().to_ascii_lowercase();
                norm == "maybeboard" || norm == "considering"
            })
        {
            continue;
        }
        let Some(raw_name) = cols.get(layout.name_col) else {
            continue;
        };
        let clean_name = raw_name.trim();
        if clean_name.is_empty() {
            continue;
        }
        let qty = layout
            .qty_col
            .and_then(|qi| cols.get(qi))
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|q| (1..=99).contains(q))
            .unwrap_or(1);

        let key = clean_name.to_ascii_lowercase();
        let entry = map
            .entry(key)
            .or_insert_with(|| (clean_name.to_owned(), 0, BTreeMap::new()));
        entry.1 = entry.1.saturating_add(qty).min(99);

        if let Some(tags_idx) = layout.tags_col
            && let Some(raw_tags) = cols.get(tags_idx)
        {
            for piece in raw_tags.split([';', ',']) {
                let tag = piece.trim().to_ascii_lowercase();
                if !tag.is_empty() && tag.len() <= 32 {
                    entry.2.insert(tag, ());
                }
            }
        }
    }

    finalize_cube_entries(map)
}

fn parse_cubecobra_plain_text(raw: &str) -> Vec<CubeCardEntry> {
    let mut map: BTreeMap<String, (String, u16, BTreeMap<String, ()>)> = BTreeMap::new();
    let mut in_maybeboard = false;
    let mut in_metadata = false;

    for raw_line in raw.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Handle Forge `.dck` bracket section headers (`[metadata]`, `[Main]`, `[Sideboard]`, `[Maybeboard]`).
        if let Some(inner) = trimmed
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            match inner.trim().to_ascii_lowercase().as_str() {
                "metadata" => {
                    in_metadata = true;
                    continue;
                }
                "maybeboard" | "considering" => {
                    in_metadata = false;
                    in_maybeboard = true;
                    continue;
                }
                "main" | "mainboard" | "deck" | "cube" | "commander" | "sideboard" => {
                    in_metadata = false;
                    in_maybeboard = false;
                    continue;
                }
                _ => {}
            }
        }

        // Handle section headers (including CubeCobra `#maybeboard`, `Maybeboard:`, `Mainboard:`).
        let header_norm = trimmed
            .trim_start_matches("//")
            .trim_start_matches('#')
            .trim()
            .trim_end_matches(':')
            .trim()
            .to_ascii_lowercase();
        let header_base = header_norm
            .split_once('(')
            .map(|(head, _)| head.trim())
            .unwrap_or(&header_norm);
        match header_base {
            "maybeboard" | "considering" => {
                in_metadata = false;
                in_maybeboard = true;
                continue;
            }
            "cube" | "main" | "mainboard" | "main deck" | "deck" | "commander" | "sideboard" => {
                in_metadata = false;
                in_maybeboard = false;
                continue;
            }
            _ => {}
        }

        if in_metadata || trimmed.starts_with("//") || trimmed.starts_with('#') || in_maybeboard {
            continue;
        }

        // Strip optional MTGO `SB:` prefix.
        let body = trimmed
            .strip_prefix("SB:")
            .or_else(|| trimmed.strip_prefix("sb:"))
            .map(str::trim)
            .unwrap_or(trimmed);

        // Skip explicit zero-quantity lines (`0 Card Name` / `0x Card Name`).
        if is_zero_quantity_line(body) {
            continue;
        }

        let (qty, after_qty) = parse_leading_quantity(body);
        let mut working = strip_leading_bracket_set(after_qty).trim().to_owned();
        let mut tags: Vec<String> = Vec::new();
        let mut skip_line = false;

        // Strip trailing annotations in any order: `^...^`, `*F*`/`*E*`/`*Foil*`/`*Etched*`/`*CMDR*`,
        // `[tag1, tag2]`, `#tag`, Forge `|SET`/`|SET|...`, and `(SET) 123` / `(SET)`.
        loop {
            let before_len = working.len();

            // 1. Trailing Archidekt caret tag `^...^`
            if let Some(stripped) = strip_trailing_delimited(&working, '^', '^') {
                working = stripped.trim().to_owned();
                continue;
            }

            // 2. Trailing foil / etched / commander marker `*F*`, `*E*`, `*Foil*`, `*Etched*`, `*CMDR*`
            if let Some(stripped) = strip_trailing_star_marker(&working) {
                working = stripped.trim().to_owned();
                continue;
            }

            // 3. Trailing Forge pipe set hint (`Card Name|FDN` or `Card Name|FDN|1` or `Card Name|FDN|[142]`)
            // Checked before generic `[tag]` stripping so `|FDN|[730]` is not read as a tag.
            if let Some(stripped) = strip_trailing_forge_set(&working) {
                working = stripped.trim().to_owned();
                continue;
            }

            // 4. Trailing bracket tags `[burn]`, `[Ramp,Artifact]`, `[Maybeboard]`
            if let Some((rest, bracket_content)) = split_trailing_brackets(&working) {
                for raw_tag in bracket_content.split(',') {
                    let no_braces = raw_tag
                        .split('{')
                        .next()
                        .unwrap_or(raw_tag)
                        .trim()
                        .to_ascii_lowercase();
                    if no_braces == "maybeboard" || no_braces == "considering" {
                        skip_line = true;
                    } else if !no_braces.is_empty() && no_braces.len() <= 32 {
                        tags.push(no_braces);
                    }
                }
                working = rest.trim().to_owned();
                continue;
            }

            // 5. Trailing inline `#tag` token
            if let Some((rest, tag)) = split_trailing_hash_tag(&working) {
                if tag == "maybeboard" || tag == "considering" {
                    skip_line = true;
                } else if !tag.is_empty() && tag.len() <= 32 {
                    tags.push(tag);
                }
                working = rest.trim().to_owned();
                continue;
            }

            // 6. Trailing `(SET) 123` or `(SET)` printing hint
            if let Some(stripped) = strip_trailing_set_hint(&working) {
                working = stripped.trim().to_owned();
                continue;
            }

            if working.len() == before_len {
                break;
            }
        }

        if skip_line || working.is_empty() {
            continue;
        }

        let key = working.to_ascii_lowercase();
        let entry = map
            .entry(key)
            .or_insert_with(|| (working, 0, BTreeMap::new()));
        entry.1 = entry.1.saturating_add(qty).min(99);
        for t in tags {
            entry.2.insert(t, ());
        }
    }

    finalize_cube_entries(map)
}

fn finalize_cube_entries(
    map: BTreeMap<String, (String, u16, BTreeMap<String, ()>)>,
) -> Vec<CubeCardEntry> {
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

fn is_zero_quantity_line(line: &str) -> bool {
    let Some((first, _rest)) = line.split_once(char::is_whitespace) else {
        return false;
    };
    let digits = first
        .strip_suffix('x')
        .or_else(|| first.strip_suffix('X'))
        .unwrap_or(first);
    digits == "0"
}

fn strip_leading_bracket_set(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix('[')
        && let Some((inside, after)) = rest.split_once(']')
    {
        let code = inside
            .split_once(':')
            .map(|(set, _cn)| set)
            .unwrap_or(inside);
        if (2..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return after.trim_start();
        }
    }
    line
}

fn strip_trailing_forge_set(s: &str) -> Option<&str> {
    let (head, tail) = s.split_once('|')?;
    let mut parts = tail.split('|');
    let set_code = parts.next()?.trim();
    if !(2..=8).contains(&set_code.len()) || !set_code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    // Forge allows `Card|SET`, `Card|SET|1`, `Card|SET|[142]`, or `Card|SET|1|$...`
    if !head.trim().is_empty() {
        Some(head)
    } else {
        None
    }
}

fn strip_trailing_delimited(s: &str, open: char, close: char) -> Option<&str> {
    let without_close = s.strip_suffix(close)?;
    let open_idx = without_close.rfind(open)?;
    Some(&s[..open_idx])
}

fn strip_trailing_star_marker(s: &str) -> Option<&str> {
    let without_end = s.strip_suffix('*')?;
    let start = without_end.rfind('*')?;
    let marker = &without_end[start + 1..];
    let is_known = matches!(
        marker.to_ascii_lowercase().as_str(),
        "f" | "e" | "foil" | "etched" | "cmdr" | "f-etch"
    );
    if is_known && start > 0 && s.as_bytes()[start - 1].is_ascii_whitespace() {
        Some(&s[..start])
    } else {
        None
    }
}

fn split_trailing_brackets(s: &str) -> Option<(&str, &str)> {
    let without_close = s.strip_suffix(']')?;
    let open_idx = without_close.rfind('[')?;
    let inside = &without_close[open_idx + 1..];
    Some((&s[..open_idx], inside))
}

fn split_trailing_hash_tag(s: &str) -> Option<(&str, String)> {
    let (rest, last) = s.rsplit_once(char::is_whitespace)?;
    let raw_tag = last.strip_prefix('#')?;
    let clean = raw_tag.trim_start_matches('!').trim().to_ascii_lowercase();
    if !clean.is_empty() {
        Some((rest, clean))
    } else {
        None
    }
}

fn strip_trailing_set_hint(s: &str) -> Option<&str> {
    // Case 1: `Card Name (SET)`
    if let Some(without_close) = s.strip_suffix(')')
        && let Some(open_idx) = without_close.rfind(" (")
    {
        let code = &without_close[open_idx + 2..];
        if (2..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Some(&s[..open_idx]);
        }
    }
    // Case 2: `Card Name (SET) 123` or `Card Name (PLST) KHM-123`
    let (before_num, collector) = s.rsplit_once(char::is_whitespace)?;
    if collector.is_empty() || collector.len() > 24 {
        return None;
    }
    let without_close = before_num.strip_suffix(')')?;
    let open_idx = without_close.rfind(" (")?;
    let code = &without_close[open_idx + 2..];
    if (2..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Some(&before_num[..open_idx]);
    }
    None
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
    if !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(qty) = digits.parse::<u16>()
        && (1..=99).contains(&qty)
    {
        return (qty, rest.trim());
    }
    (1, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_cube_preserves_commas_split_cards_and_strips_annotations() {
        let raw = "\u{feff}# Vintage Cube\n\
            1 Ragavan, Nimble Pilferer (MH2) 138 *F* [aggro,treasure] ^Have,#ff0000^\n\
            1x Urza, Lord High Artificer (MH1) 75 *E* #artifact\n\
            Fire // Ice (DMR) 215\n\
            1 [2X2] Lightning Bolt #burn\n\
            0 Excluded Card\n\
            #maybeboard\n\
            1 Maybe Card\n\
            Mainboard:\n\
            2x Fetchland Placeholder\n";

        let entries = parse_cubecobra_payload(raw);
        let by_name: BTreeMap<&str, &CubeCardEntry> =
            entries.iter().map(|e| (e.name.as_str(), e)).collect();

        assert_eq!(entries.len(), 5);
        assert_eq!(by_name["Ragavan, Nimble Pilferer"].quantity, 1);
        assert_eq!(
            by_name["Ragavan, Nimble Pilferer"].tags,
            vec!["aggro", "treasure"]
        );
        assert_eq!(by_name["Urza, Lord High Artificer"].tags, vec!["artifact"]);
        assert!(by_name.contains_key("Fire // Ice"));
        assert_eq!(by_name["Lightning Bolt"].tags, vec!["burn"]);
        assert_eq!(by_name["Fetchland Placeholder"].quantity, 2);
        assert!(!by_name.contains_key("Excluded Card"));
        assert!(!by_name.contains_key("Maybe Card"));
    }

    #[test]
    fn cubecobra_csv_handles_quoted_commas_maybeboard_and_tags() {
        let csv = "\u{feff}name,CMC,Type,Color,Set,Collector Number,Rarity,Color Category,status,Finish,maybeboard,image URL,image Back URL,tags,Notes,MTGO ID\r\n\
            \"Ragavan, Nimble Pilferer\",1,Legendary Creature,R,mh2,138,mythic,Red,Owned,Non-foil,false,,,\"aggro;treasure\",\"\",90655\r\n\
            \"Kroxa, Titan of Death's Hunger\",2,Legendary Creature,BR,thb,221,mythic,Multicolored,Owned,Foil,false,,,\"graveyard\",\"\",79566\r\n\
            \"Bolas's Citadel\",6,Legendary Artifact,B,war,79,rare,Black,Owned,Foil,true,,,\"combo\",\"\",71764\r\n\
            Fire // Ice,2,Instant,UR,dmr,215,uncommon,Multicolored,Owned,Non-foil,false,,,\"tempo\",\"\",107721\r\n";

        let entries = parse_cubecobra_payload(csv);
        let by_name: BTreeMap<&str, &CubeCardEntry> =
            entries.iter().map(|e| (e.name.as_str(), e)).collect();

        assert_eq!(entries.len(), 3);
        assert_eq!(
            by_name["Ragavan, Nimble Pilferer"].tags,
            vec!["aggro", "treasure"]
        );
        assert!(by_name.contains_key("Kroxa, Titan of Death's Hunger"));
        assert!(by_name.contains_key("Fire // Ice"));
        assert!(!by_name.contains_key("Bolas's Citadel"));
    }

    #[test]
    fn parses_forge_dck_and_xmage_cube_exports() {
        let forge = "[metadata]\n\
            name=Foundations Student Cube\n\
            [Main]\n\
            1 Healer's Hawk|FDN\n\
            1 Healer's Hawk|FDN|1\n\
            1 Hinterland Sanctifier|FDN|[730]\n\
            [Maybeboard]\n\
            1 Skipped Card|FDN\n";
        let forge_entries = parse_cubecobra_payload(forge);
        let by_name: BTreeMap<&str, &CubeCardEntry> =
            forge_entries.iter().map(|e| (e.name.as_str(), e)).collect();
        assert_eq!(forge_entries.len(), 2);
        assert_eq!(by_name["Healer's Hawk"].quantity, 2);
        assert_eq!(by_name["Hinterland Sanctifier"].quantity, 1);
        assert!(!by_name.contains_key("Skipped Card"));

        let xmage = "1 [FDN:142] Healer's Hawk\n1 [FDN:730] Hinterland Sanctifier\n";
        let xmage_entries = parse_cubecobra_payload(xmage);
        let xmage_by_name: BTreeMap<&str, &CubeCardEntry> =
            xmage_entries.iter().map(|e| (e.name.as_str(), e)).collect();
        assert_eq!(xmage_entries.len(), 2);
        assert_eq!(xmage_by_name["Healer's Hawk"].quantity, 1);
        assert_eq!(xmage_by_name["Hinterland Sanctifier"].quantity, 1);
    }

    #[test]
    fn cubecobra_csv_handles_multiline_quoted_notes_and_board_column() {
        let csv = "name,CMC,Type,Color,Set,Collector Number,board,maybeboard,tags,Notes\n\
            \"Healer's Hawk\",1,Creature,W,fdn,142,mainboard,false,\"flyers\",\"Line 1\nLine 2\"\n\
            \"Time Vault\",2,Artifact,C,vma,287,maybeboard,false,\"combo\",\"\"\n";
        let entries = parse_cubecobra_payload(csv);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Healer's Hawk");
        assert_eq!(entries[0].tags, vec!["flyers"]);
    }
}
