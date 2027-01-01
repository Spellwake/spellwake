//! Authenticated HTTP routes for Spellwake Open Play Custom Card Studio, binary art
//! delivery, Vision OCR fallback import, in-match revealed custom cards, and Quick Test.

use super::*;
use crate::{
    ai_runtime::{VisionImportError, merge_set_rules_plugin},
    custom_cards::{
        CreateCustomCardRequest, CustomCardDeckUsageItem, PatchCustomCardRequest,
        PlaytestCustomCardRequest, PlaytestCustomCardResponse, PutBakedFaceRequest,
        SaveCustomCardRevisionRequest, SavedCustomCardResponse, StandardizeRequest,
        VisionImportRequest, validate_and_decode_baked_face_bytes, validate_card_presentation,
        validate_set_rules_plugin,
    },
};
use base64::Engine as _;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, SetRulesPlugin, detect_missing_plugin_subtypes,
};
use spellwake_oracle_compiler::standardize::StandardizeFaceInput;

/// 64 KiB body limit for compile and standardize requests (accommodates SetRulesPlugin payloads).
const MAX_COMPILE_BODY_BYTES: usize = 64 * 1024;

/// 512 KiB body limit for create/save custom card requests (supports up to 2x 128 KiB base64 art).
const MAX_SAVE_CARD_BODY_BYTES: usize = 512 * 1024;

/// 768 KiB body limit for Vision OCR fallback image uploads and baked card face uploads
/// (512 KiB decoded + base64 overhead).
const MAX_VISION_BODY_BYTES: usize = 768 * 1024;
const MAX_BAKED_FACE_BODY_BYTES: usize = 768 * 1024;

/// Immutable private browser cache header applied strictly to `200 OK` binary art responses.
pub(super) const IMMUTABLE_PRIVATE_ART_CACHE: &str = "private, max-age=31536000, immutable";

/// Identify revision-addressed binary art paths that may keep their immutable cache headers on 200.
pub(super) fn is_immutable_art_path(path: &str) -> bool {
    path.starts_with("/v1/sealed/stills/")
        || (path.starts_with("/v1/custom-cards/revisions/")
            && (path.contains("/art/") || path.contains("/baked/")))
        || (path.starts_with("/v1/rooms/")
            && path.contains("/lent-decks/")
            && path.contains("/face-art/"))
        || (path.starts_with("/v1/games/")
            && path.contains("/custom-cards/")
            && path.contains("/art/"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListCustomCardsQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
    #[serde(default)]
    include_archived: Option<bool>,
    #[serde(default)]
    search: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContextQuery {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    context_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteCardQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    request_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BinaryArtRow {
    mime_type: String,
    art_sha256: String,
    art_base64: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedRevisionAck {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    resource_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    revision_id: Uuid,
    revision_number: String,
    #[serde(default)]
    removed_from_decks: Vec<CustomCardDeckUsageItem>,
}

/// `POST /v1/custom-cards/compile`: live Stage 1 AST + Stage 2 engine lowering check.
pub(super) async fn compile(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_COMPILE_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: CustomCardCompileInput = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if let Some(ref plugin) = input.set_plugin
        && let Err(reason) = validate_set_rules_plugin(plugin)
    {
        return fail(StatusCode::BAD_REQUEST, "setPlugin", reason);
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            match config.custom_compiler.compile(input) {
                Ok(compiled) => success(compiled.report),
                Err(_) => unavailable(),
            }
        })
        .await
}

/// `POST /v1/custom-cards/standardize`: deterministic Foundations/M25+ pass followed by
/// iterative Terra (`gpt-6.1-terra`) Oracle phrasing standardization with compiler-in-the-loop
/// Stage 1 + Stage 2 validation.
pub(super) async fn standardize(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_COMPILE_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: StandardizeRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if let Some(ref plugin) = input.set_plugin
        && let Err(reason) = validate_set_rules_plugin(plugin)
    {
        return fail(StatusCode::BAD_REQUEST, "setPlugin", reason);
    }
    if input.faces.is_empty() || input.faces.len() > 2 {
        return fail(StatusCode::BAD_REQUEST, "faces", "invalid");
    }
    let layout = input.layout.unwrap_or_else(|| {
        if input.faces.len() == 2 {
            "transform".to_owned()
        } else {
            "normal".to_owned()
        }
    });
    let rarity = input.rarity.unwrap_or_else(|| "rare".to_owned());
    let set_plugin = input.set_plugin.clone();

    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };

            let to_compile_input =
                |faces: &[StandardizeFaceInput], plugin: Option<SetRulesPlugin>| CustomCardCompileInput {
                    layout: layout.clone(),
                    rarity: rarity.clone(),
                    faces: faces
                        .iter()
                        .map(|f| CustomCardFaceRules {
                            name: f.name.clone(),
                            mana_cost: f.mana_cost.clone(),
                            type_line: f.type_line.clone(),
                            oracle_text: f.oracle_text.clone(),
                            power: f.power.clone(),
                            toughness: f.toughness.clone(),
                            loyalty: f.loyalty.clone(),
                            defense: f.defense.clone(),
                            color_indicator: f.color_indicator.clone(),
                        })
                        .collect(),
                    set_plugin: plugin,
                };

            // Fast pass 1: deterministic Foundations/M25+ normalizer + compiler check.
            let det = match config.custom_compiler.standardize(input.faces.clone()) {
                Ok(output) => output,
                Err(_) => return unavailable(),
            };
            let det_compile_input = to_compile_input(&det.faces, set_plugin.clone());
            let det_compiled = match config.custom_compiler.compile(det_compile_input.clone()) {
                Ok(compiled) => compiled,
                Err(_) => return unavailable(),
            };

            if det.changed && det_compiled.report.stage2_playable {
                return success(json!({
                    "faces": det.faces,
                    "changes": det.changes,
                    "changed": true,
                    "status": "standardized",
                    "playable": true,
                    "attempts": 0,
                    "failureReason": null,
                    "usedAi": false,
                    "compileReport": det_compiled.report,
                }));
            }

            // Pass 1.5: Deterministic Layer 1 custom subtype detection (creature & non-creature
            // subtypes printed verbatim on the card's type line). Zero LLM cost, and prevents
            // Pass 2 from stalling on unsupported custom subtypes.
            let mut effective_plugin: Option<SetRulesPlugin> = set_plugin.clone();
            let mut effective_report = det_compiled.report.clone();
            let mut detected_subtype_summary: Option<String> = None;

            if !det_compiled.report.stage2_playable {
                let detected = detect_missing_plugin_subtypes(
                    &det_compile_input.faces,
                    config.custom_compiler.vocabulary(),
                    set_plugin.as_ref(),
                );
                if !detected.is_empty() {
                    let merged = merge_set_rules_plugin(set_plugin.as_ref(), &detected);
                    let base_ct = set_plugin.as_ref().map_or(0, |p| p.creature_types.len());
                    let base_cs = set_plugin.as_ref().map_or(0, |p| p.custom_subtypes.len());
                    let mut added_labels = Vec::new();
                    added_labels.extend(merged.creature_types.iter().skip(base_ct).cloned());
                    added_labels.extend(merged.custom_subtypes.iter().skip(base_cs).cloned());
                    if !added_labels.is_empty() {
                        let raw_summary = format!(
                            "Added custom subtype(s) to set Rules Engine Plugin: {}",
                            added_labels.join(", ")
                        );
                        let summary: String = raw_summary.chars().take(280).collect();
                        if let Ok(sub_compiled) = config
                            .custom_compiler
                            .compile(to_compile_input(&det.faces, Some(merged.clone())))
                        {
                            if sub_compiled.report.stage2_playable {
                                return success(json!({
                                    "faces": det.faces,
                                    "changes": det.changes,
                                    "changed": det.changed,
                                    "status": "standardized",
                                    "playable": true,
                                    "attempts": 0,
                                    "failureReason": null,
                                    "usedAi": false,
                                    "compileReport": sub_compiled.report,
                                    "suggestedSetPlugin": merged,
                                    "pluginSummary": summary,
                                }));
                            }
                            effective_plugin = Some(merged);
                            effective_report = sub_compiled.report;
                            detected_subtype_summary = Some(summary);
                        }
                    }
                }
            }

            // Helper for returning the deterministic (Pass 1 + Pass 1.5) result with 200 OK
            // whenever the optional LLM phrasing enhancer is unconfigured or unavailable.
            let deterministic_fallback_response = |failure_reason: Option<&str>| {
                let playable = effective_report.stage2_playable;
                let status = if playable {
                    if det.changed {
                        "standardized"
                    } else {
                        "unchanged"
                    }
                } else if det.changed {
                    "standardized"
                } else {
                    "failed"
                };
                let mut payload = json!({
                    "faces": det.faces,
                    "changes": det.changes,
                    "changed": det.changed,
                    "status": status,
                    "playable": playable,
                    "attempts": 0,
                    "failureReason": if playable { None } else { failure_reason },
                    "usedAi": false,
                    "compileReport": effective_report,
                });
                if let (Some(plugin), Some(summary)) =
                    (effective_plugin.as_ref(), detected_subtype_summary.as_ref())
                    && let Some(obj) = payload.as_object_mut()
                {
                    obj.insert("suggestedSetPlugin".to_owned(), json!(plugin));
                    obj.insert("pluginSummary".to_owned(), json!(summary));
                }
                success(payload)
            };

            // Pass 2: iterative AI phrasing standardization (Antigravity / Gemini by default,
            // or legacy Codex) validated against the live rules compiler (with any detected
            // Layer 1 subtypes active) until Stage 2 playable, assistant declines, or max attempts hit.
            let Some(terra) = config.codex_vision.as_ref() else {
                return deterministic_fallback_response(Some(
                    "Card phrasing assistant isn’t available right now.",
                ));
            };

            let pass2_plugin = effective_plugin.clone();
            let terra_res = terra.standardize_phrasing(
                account_id,
                &layout,
                &rarity,
                &det.faces,
                &effective_report,
                |candidate_faces| {
                    config
                        .custom_compiler
                        .compile(to_compile_input(candidate_faces, pass2_plugin.clone()))
                        .map(|compiled| compiled.report)
                        .map_err(|err| err.to_string())
                },
            );

            match terra_res {
                Ok(res) => {
                    if res.compile_report.stage2_playable {
                        let mut payload = json!({
                            "faces": res.faces,
                            "changes": res.changes,
                            "changed": res.changed,
                            "status": res.status,
                            "playable": true,
                            "attempts": res.attempts,
                            "failureReason": res.failure_reason,
                            "usedAi": true,
                            "compileReport": res.compile_report,
                        });
                        if let (Some(plugin), Some(summary)) =
                            (effective_plugin.as_ref(), detected_subtype_summary.as_ref())
                            && let Some(obj) = payload.as_object_mut()
                        {
                            obj.insert("suggestedSetPlugin".to_owned(), json!(plugin));
                            obj.insert("pluginSummary".to_owned(), json!(summary));
                        }
                        return success(payload);
                    }

                    let pass2_timed_out = res
                        .failure_reason
                        .as_deref()
                        .is_some_and(|r| r.to_ascii_lowercase().contains("timed out"));
                    if !pass2_timed_out {
                        // Pass 3: silently attempt to synthesize + independently audit a minimal
                        // Set Rules Engine Plugin patch (Layer 1 subtypes / Layer 2 keyword macros /
                        // Layer 3 engine hooks) on top of Pass 2's best faces + any detected subtypes.
                        let pass3_faces: &[StandardizeFaceInput] =
                            if res.changed { &res.faces } else { &det.faces };
                        let pass3_report = if res.changed {
                            &res.compile_report
                        } else {
                            &effective_report
                        };
                        let plugin_attempt = terra.synthesize_and_audit_set_plugin(
                            &layout,
                            &rarity,
                            pass3_faces,
                            pass3_report,
                            effective_plugin.as_ref(),
                            |candidate_plugin| {
                                config
                                    .custom_compiler
                                    .compile(to_compile_input(
                                        pass3_faces,
                                        Some(candidate_plugin.clone()),
                                    ))
                                    .map(|compiled| compiled.report)
                                    .map_err(|err| err.to_string())
                            },
                        );
                        match plugin_attempt {
                            Ok(Some(synth)) => {
                                return success(json!({
                                    "faces": pass3_faces,
                                    "changes": res.changes,
                                    "changed": res.changed,
                                    "status": "standardized",
                                    "playable": synth.compile_report.stage2_playable,
                                    "attempts": res.attempts,
                                    "failureReason": null,
                                    "usedAi": true,
                                    "compileReport": synth.compile_report,
                                    "suggestedSetPlugin": synth.plugin,
                                    "pluginSummary": synth.summary,
                                }));
                            }
                            Ok(None) => {}
                            Err(err) => {
                                tracing::warn!(
                                    %err,
                                    "Pass 3 set-plugin synthesis failed softly; returning Pass 2 result"
                                );
                            }
                        }
                    }
                    success(json!({
                        "faces": res.faces,
                        "changes": res.changes,
                        "changed": res.changed,
                        "status": res.status,
                        "playable": res.compile_report.stage2_playable,
                        "attempts": res.attempts,
                        "failureReason": res.failure_reason,
                        "usedAi": true,
                        "compileReport": res.compile_report,
                    }))
                }
                Err(VisionImportError::RateLimited) => {
                    tracing::warn!("custom card standardize rate-limited for account");
                    fail(StatusCode::TOO_MANY_REQUESTS, "rate", "limited")
                }
                Err(err @ (VisionImportError::Timeout | VisionImportError::MalformedOutput(_))) => {
                    tracing::warn!(%err, "custom card standardize failed softly");
                    if det_compiled.report.stage2_playable {
                        success(json!({
                            "faces": det.faces,
                            "changes": det.changes,
                            "changed": det.changed,
                            "status": if det.changed { "standardized" } else { "unchanged" },
                            "playable": true,
                            "attempts": 0,
                            "failureReason": null,
                            "usedAi": false,
                            "compileReport": det_compiled.report,
                        }))
                    } else {
                        let reason = match err {
                            VisionImportError::Timeout => {
                                "Took too long to rewrite this card. Try simplifying one ability at a time."
                            }
                            _ => {
                                "Couldn’t rewrite this card right now. Please try again."
                            }
                        };
                        success(json!({
                            "faces": input.faces,
                            "changes": Vec::<serde_json::Value>::new(),
                            "changed": false,
                            "status": "failed",
                            "playable": false,
                            "attempts": 0,
                            "failureReason": reason,
                            "usedAi": true,
                            "compileReport": det_compiled.report,
                        }))
                    }
                }
                Err(
                    err @ (VisionImportError::InvalidImage(_)
                    | VisionImportError::Busy
                    | VisionImportError::Unavailable(_)
                    | VisionImportError::Transport(_)),
                ) => {
                    tracing::warn!(
                        %err,
                        "custom card standardize assistant unavailable; returning deterministic result"
                    );
                    let reason = match err {
                        VisionImportError::Busy => {
                            "Card phrasing assistant is busy right now. Please try again in a moment."
                        }
                        _ => "Card phrasing assistant isn’t available right now.",
                    };
                    deterministic_fallback_response(Some(reason))
                }
            }
        })
        .await
}

/// `POST /v1/custom-cards/import-vision`: Codex Vision OCR fallback for external card images.
pub(super) async fn import_vision(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_VISION_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: VisionImportRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let Some(vision) = config.codex_vision.as_ref() else {
                return unavailable();
            };
            if !matches!(
                input.source_kind.as_str(),
                "external_png" | "external_image"
            ) {
                return fail(StatusCode::BAD_REQUEST, "source", "invalid");
            }
            let Some((mime_type, image_base64)) = parse_vision_data_url(&input.image_data_url)
            else {
                return fail(StatusCode::BAD_REQUEST, "image", "invalid");
            };
            let extracted = match vision.extract_card(account_id, mime_type, image_base64) {
                Ok(card) => card,
                Err(err @ VisionImportError::InvalidImage(_)) => {
                    tracing::warn!(%err, "custom card vision OCR rejected image");
                    return fail(StatusCode::BAD_REQUEST, "image", "invalid");
                }
                Err(VisionImportError::RateLimited) => {
                    tracing::warn!("custom card vision OCR rate-limited");
                    return fail(StatusCode::TOO_MANY_REQUESTS, "rate", "limited");
                }
                Err(err @ VisionImportError::MalformedOutput(_)) => {
                    tracing::warn!(%err, "custom card vision OCR returned malformed output");
                    return fail(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "vision",
                        "could_not_extract_card",
                    );
                }
                Err(
                    err @ (VisionImportError::Busy
                    | VisionImportError::Unavailable(_)
                    | VisionImportError::Timeout
                    | VisionImportError::Transport(_)),
                ) => {
                    tracing::warn!(%err, "custom card vision OCR unavailable");
                    return unavailable();
                }
            };

            let std_inputs: Vec<StandardizeFaceInput> = extracted
                .faces
                .iter()
                .map(|face| StandardizeFaceInput {
                    name: face.name.clone(),
                    mana_cost: face.mana_cost.clone(),
                    type_line: face.type_line.clone(),
                    oracle_text: face.oracle_text.clone(),
                    power: face.power.clone(),
                    toughness: face.toughness.clone(),
                    loyalty: face.loyalty.clone(),
                    defense: face.defense.clone(),
                    color_indicator: face.color_indicator.clone(),
                })
                .collect();

            let standardized = match config.custom_compiler.standardize(std_inputs) {
                Ok(out) => out,
                Err(_) => return unavailable(),
            };

            let compile_faces: Vec<CustomCardFaceRules> = standardized
                .faces
                .iter()
                .map(|face| CustomCardFaceRules {
                    name: face.name.clone(),
                    mana_cost: face.mana_cost.clone(),
                    type_line: face.type_line.clone(),
                    oracle_text: face.oracle_text.clone(),
                    power: face.power.clone(),
                    toughness: face.toughness.clone(),
                    loyalty: face.loyalty.clone(),
                    defense: face.defense.clone(),
                    color_indicator: face.color_indicator.clone(),
                })
                .collect();

            let compile_report = match config.custom_compiler.compile(CustomCardCompileInput {
                layout: extracted.layout.clone(),
                rarity: extracted.rarity.clone(),
                faces: compile_faces.clone(),
                set_plugin: None,
            }) {
                Ok(compiled) => compiled.report,
                Err(_) => return unavailable(),
            };

            let flavor_texts: Vec<Option<String>> = extracted
                .faces
                .iter()
                .map(|face| face.flavor_text.clone())
                .collect();
            let artist = extracted.faces.first().and_then(|face| face.artist.clone());

            success(json!({
                "cards": [
                    {
                        "layout": extracted.layout,
                        "rarity": extracted.rarity,
                        "faces": compile_faces,
                        "flavorTexts": flavor_texts,
                        "collectorNote": null,
                        "artist": artist,
                        "artCropBox": extracted.art_crop_box,
                        "standardized": standardized,
                        "compiled": compile_report,
                    }
                ],
                "warnings": extracted.warnings,
            }))
        })
        .await
}

/// `GET /v1/custom-cards`: paginated owner vault listing.
pub(super) async fn list(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<ListCustomCardsQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
        || query
            .search
            .as_deref()
            .is_some_and(|s| s.chars().count() > 100 || s.contains('\0'))
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "read_my_custom_cards",
                    &json!({
                        "p_after": query.after,
                        "p_limit": limit,
                        "p_include_archived": query.include_archived.unwrap_or(false),
                        "p_search": query.search,
                    }),
                )
            });
            relay_custom_rpc(result, StatusCode::OK)
        })
        .await
}

/// `POST /v1/custom-cards`: authoritatively recompile and persist a new custom card (rev 1).
pub(super) async fn create(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_SAVE_CARD_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: CreateCustomCardRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    if input
        .primary_printing
        .as_ref()
        .is_some_and(|p| !p.valid_for(&input.layout))
    {
        return fail(StatusCode::BAD_REQUEST, "primaryPrinting", "invalid");
    }
    let mut validated = match validate_card_presentation(
        input.layout,
        input.rarity,
        input.faces,
        input.visual_frame_accents,
        input.flavor_texts,
        input.collector_note,
        input.art,
    ) {
        Ok(v) => v,
        Err(reason) => return fail(StatusCode::BAD_REQUEST, "card", reason),
    };
    if let Some(ref plugin) = input.set_plugin
        && let Err(reason) = validate_set_rules_plugin(plugin)
    {
        return fail(StatusCode::BAD_REQUEST, "setPlugin", reason);
    }
    validated.compile_input.set_plugin = input.set_plugin;
    if validated
        .arts
        .iter()
        .any(|art| art.art_base64_canonical.is_none())
    {
        return fail(
            StatusCode::BAD_REQUEST,
            "art",
            "new card requires art bytes",
        );
    }

    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let compiled = match config
                .custom_compiler
                .compile(validated.compile_input.clone())
            {
                Ok(c) => c,
                Err(_) => return unavailable(),
            };
            let card_name = canonical_card_name(&validated.compile_input.faces);
            let payload = json!({
                "name": card_name,
                "layout": validated.compile_input.layout,
                "rarity": validated.compile_input.rarity,
                "rulesSha256": compiled.report.rules_sha256,
                "compilerRevision": compiled.report.compiler_revision,
                "facesRules": validated.compile_input.faces,
                "primaryPrinting": input.primary_printing,
                "visualFrameAccents": validated.visual_frame_accents,
                "flavorTexts": validated.flavor_texts,
                "collectorNote": validated.collector_note,
                "stage1Parsed": compiled.report.stage1_parsed,
                "stage2Playable": compiled.report.stage2_playable,
                "art": validated.arts,
            });
            let backend = match config.backend("spellwake-custom-card-create") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<SavedRevisionAck>, _> = backend.rpc(
                "create_custom_card_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": input.request_id,
                    "p_payload": payload,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => (
                    StatusCode::CREATED,
                    Json(ApiResponse::Success {
                        data: SavedCustomCardResponse {
                            custom_card_id: data.resource_id,
                            revision_id: data.revision_id,
                            revision_number: data.revision_number,
                            compile: compiled.report,
                            removed_from_decks: Vec::new(),
                        },
                    }),
                )
                    .into_response(),
                Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
                _ => unavailable(),
            }
        })
        .await
}

/// `POST /v1/custom-cards/{card}/revisions`: authoritatively recompile and save an immutable rev.
pub(super) async fn save_revision(
    State(state): State<ApiState>,
    card_path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let card_id = match identifier(card_path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "card", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_SAVE_CARD_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: SaveCustomCardRevisionRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.request_id.is_nil() || input.expected_revision_id.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    if input
        .primary_printing
        .as_ref()
        .is_some_and(|p| !p.valid_for(&input.layout))
    {
        return fail(StatusCode::BAD_REQUEST, "primaryPrinting", "invalid");
    }
    let mut validated = match validate_card_presentation(
        input.layout,
        input.rarity,
        input.faces,
        input.visual_frame_accents,
        input.flavor_texts,
        input.collector_note,
        input.art,
    ) {
        Ok(v) => v,
        Err(reason) => return fail(StatusCode::BAD_REQUEST, "card", reason),
    };
    if let Some(ref plugin) = input.set_plugin
        && let Err(reason) = validate_set_rules_plugin(plugin)
    {
        return fail(StatusCode::BAD_REQUEST, "setPlugin", reason);
    }
    validated.compile_input.set_plugin = input.set_plugin;

    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let compiled = match config
                .custom_compiler
                .compile(validated.compile_input.clone())
            {
                Ok(c) => c,
                Err(_) => return unavailable(),
            };
            let card_name = canonical_card_name(&validated.compile_input.faces);
            let payload = json!({
                "name": card_name,
                "layout": validated.compile_input.layout,
                "rarity": validated.compile_input.rarity,
                "rulesSha256": compiled.report.rules_sha256,
                "compilerRevision": compiled.report.compiler_revision,
                "facesRules": validated.compile_input.faces,
                "primaryPrinting": input.primary_printing,
                "visualFrameAccents": validated.visual_frame_accents,
                "flavorTexts": validated.flavor_texts,
                "collectorNote": validated.collector_note,
                "stage1Parsed": compiled.report.stage1_parsed,
                "stage2Playable": compiled.report.stage2_playable,
                "confirmRemoveFromDecks": input.confirm_remove_from_decks,
                "art": validated.arts,
            });
            let backend = match config.backend("spellwake-custom-card-save") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<SavedRevisionAck>, _> = backend.rpc(
                "save_custom_card_revision_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": input.request_id,
                    "p_card_id": card_id,
                    "p_expected_revision": input.expected_revision_id,
                    "p_payload": payload,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => success(SavedCustomCardResponse {
                    custom_card_id: data.resource_id,
                    revision_id: data.revision_id,
                    revision_number: data.revision_number,
                    compile: compiled.report,
                    removed_from_decks: data.removed_from_decks,
                }),
                Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
                _ => unavailable(),
            }
        })
        .await
}

/// `POST /v1/custom-cards/playtest`: launch a non-patron private 1v1 mid-game playtest
/// match against a Basic Bot with the custom card in the player's starting hand.
pub(super) async fn playtest(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_COMPILE_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: PlaytestCustomCardRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.request_id.is_nil() || input.custom_card_revision_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    if let Some(ref plugin) = input.set_plugin
        && let Err(reason) = validate_set_rules_plugin(plugin)
    {
        return fail(StatusCode::BAD_REQUEST, "setPlugin", reason);
    }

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
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let (Some(runtime), Some(manifest), Some(owner)) = (
                config.native_views.as_ref(),
                config.admission.as_ref(),
                config.native_host_owner.as_ref(),
            ) else {
                return unavailable();
            };

            // Owner-scoped read enforced by Postgres RLS on `app.custom_card_revision`.
            #[derive(Deserialize)]
            struct StoredRevisionRow {
                layout: String,
                rarity: String,
                rules_sha256: String,
                faces_rules_json: Vec<CustomCardFaceRules>,
                stage2_playable: bool,
            }
            let rev_rows = match client.authenticated_table_get(
                &token,
                &format!(
                    "/rest/v1/custom_card_revision?id=eq.{}&select=layout,rarity,rules_sha256,faces_rules_json,stage2_playable&limit=1",
                    input.custom_card_revision_id
                ),
            ) {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            let Some(rev_val) = rev_rows.as_array().and_then(|arr| arr.first()).cloned() else {
                return fail(StatusCode::NOT_FOUND, "card", "unavailable");
            };
            let Ok(rev) = serde_json::from_value::<StoredRevisionRow>(rev_val) else {
                return unavailable();
            };
            if !rev.stage2_playable {
                return fail(StatusCode::CONFLICT, "card", "not_playable");
            }
            if !crate::native_game::is_playtestable_custom_layout(&rev.layout) {
                return fail(StatusCode::CONFLICT, "card", "layout_not_playtestable");
            }

            let compiled = match config.custom_compiler.compile(CustomCardCompileInput {
                layout: rev.layout.clone(),
                rarity: rev.rarity.clone(),
                faces: rev.faces_rules_json.clone(),
                set_plugin: input.set_plugin.clone(),
            }) {
                Ok(c) => c,
                Err(_) => return unavailable(),
            };
            if !compiled.report.stage2_playable || compiled.report.rules_sha256 != rev.rules_sha256 {
                return fail(StatusCode::CONFLICT, "card", "not_playable");
            }

            let Some(profile_id) = manifest.single_match_profile_for_table(
                "vintage",
                crate::decks::PlayMode::Open,
                1,
                2,
                None,
            ) else {
                return unavailable();
            };

            let Ok(deck_plan) = crate::native_game::build_playtest_deck_plan(
                runtime.admission_programs(),
                manifest,
            ) else {
                return unavailable();
            };

            let backend = match config.backend("spellwake-custom-card-playtest") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };

            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct PlaytestRoomCreated {
                #[serde(deserialize_with = "crate::identifiers::uuid")]
                room_id: Uuid,
                #[allow(dead_code)]
                revision: crate::amount::Amount,
            }
            let created: Result<ApiResponse<PlaytestRoomCreated>, _> = backend.rpc(
                "create_custom_card_playtest_room_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": input.request_id,
                    "p_custom_card_revision_id": input.custom_card_revision_id,
                    "p_profile_id": profile_id,
                    "p_human_entries": deck_plan.human_official,
                    "p_bot_entries": deck_plan.bot_official,
                }),
            );
            let room_id = match created {
                Ok(ApiResponse::Success { data }) => data.room_id,
                Ok(ApiResponse::Fail { data }) => return map_custom_card_fail(data),
                _ => return unavailable(),
            };

            #[derive(Deserialize)]
            #[serde(tag = "phase", rename_all = "snake_case")]
            enum PlaytestRoomState {
                Preparing,
                Ready {
                    #[serde(rename = "roomId", deserialize_with = "crate::identifiers::uuid")]
                    room_id: Uuid,
                    revision: crate::amount::Amount,
                },
                Reserved {
                    #[serde(rename = "matchId", deserialize_with = "crate::identifiers::uuid")]
                    match_id: Uuid,
                    #[serde(rename = "gameId", deserialize_with = "crate::identifiers::uuid")]
                    game_id: Uuid,
                },
                Active {
                    #[serde(rename = "matchId", deserialize_with = "crate::identifiers::uuid")]
                    match_id: Uuid,
                    #[serde(rename = "gameId", deserialize_with = "crate::identifiers::uuid")]
                    game_id: Uuid,
                },
            }

            let mut woke = false;
            let mut room_state = PlaytestRoomState::Preparing;
            for attempt in 0..16 {
                let polled: Result<ApiResponse<PlaytestRoomState>, _> = backend.rpc(
                    "read_custom_playtest_room_state",
                    &json!({ "p_room": room_id }),
                );
                room_state = match polled {
                    Ok(ApiResponse::Success { data }) => data,
                    Ok(ApiResponse::Fail { data }) => return map_custom_card_fail(data),
                    _ => return unavailable(),
                };
                if !matches!(room_state, PlaytestRoomState::Preparing) {
                    break;
                }
                if !woke {
                    woke = config.wake_ai_runtime();
                }
                if !woke || attempt == 15 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(150));
            }

            let (match_id, game_id) = match room_state {
                PlaytestRoomState::Preparing => {
                    return fail(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "bot",
                        "Basic Bot is warming up. Try again in a moment.",
                    );
                }
                PlaytestRoomState::Active { match_id, game_id } => {
                    let repo = crate::native_game::NativeSourceRepository::new(backend.clone());
                    let Some(context_id) = repo
                        .read(game_id)
                        .ok()
                        .flatten()
                        .map(|src| src.context_ids().0)
                    else {
                        return unavailable();
                    };
                    return success(PlaytestCustomCardResponse {
                        match_id,
                        game_id,
                        context_id,
                        room_id,
                    });
                }
                PlaytestRoomState::Reserved { match_id, game_id } => (match_id, game_id),
                PlaytestRoomState::Ready {
                    room_id: ready_room,
                    revision,
                } => {
                    let prep_repo =
                        crate::native_game::preparation_source::NativePreparationRepository::new(
                            backend.clone(),
                        );
                    let release = manifest.release_id();
                    let legality = manifest.legality_revision_id();
                    let Ok(Some(observation)) =
                        prep_repo.room(ready_room, &revision, release, legality)
                    else {
                        return unavailable();
                    };
                    let Ok(Some((qualification, inputs))) = manifest
                        .prepare_event_start_with_custom_plugin(
                            &prep_repo,
                            runtime.admission_programs(),
                            &observation,
                            input.set_plugin.as_ref(),
                        )
                    else {
                        return fail(StatusCode::CONFLICT, "card", "not_playable");
                    };
                    #[derive(Deserialize)]
                    #[serde(rename_all = "camelCase")]
                    struct Reservation {
                        #[serde(deserialize_with = "crate::identifiers::uuid")]
                        resource_id: Uuid,
                        #[serde(deserialize_with = "crate::identifiers::uuid")]
                        game_id: Uuid,
                    }
                    let started: Result<ApiResponse<Reservation>, _> = backend.rpc(
                        "start_room_match",
                        &json!({
                            "p_room": ready_room,
                            "p_expected": revision.to_string(),
                            "p_release": release,
                            "p_legality": legality,
                            "p_qualification": qualification,
                            "p_inputs": inputs,
                            "p_request": Uuid::new_v4(),
                        }),
                    );
                    match started {
                        Ok(ApiResponse::Success { data }) => (data.resource_id, data.game_id),
                        Ok(ApiResponse::Fail { data }) => return map_custom_card_fail(data),
                        _ => return unavailable(),
                    }
                }
            };

            // Wake AI runner to deliver the match-scoped grant, then open directly into
            // mid-game Turn 5 Precombat Main Phase with the custom card in hand.
            let _ = config.wake_ai_runtime();
            let mut context_id = None;
            for attempt in 0..20 {
                match crate::native_game::open_custom_playtest_game_with_runtime(
                    backend.clone(),
                    runtime,
                    manifest,
                    owner,
                    game_id,
                    input.set_plugin.as_ref(),
                ) {
                    Ok(
                        crate::native_game::OpenGameOutcome::Opened { context_id: ctx }
                        | crate::native_game::OpenGameOutcome::AlreadyActive { context_id: ctx },
                    ) => {
                        context_id = Some(ctx);
                        break;
                    }
                    Ok(crate::native_game::OpenGameOutcome::PendingStarter) => {
                        if attempt == 0 || attempt == 5 {
                            let _ = config.wake_ai_runtime();
                        }
                        std::thread::sleep(Duration::from_millis(125));
                    }
                    Err(err) => {
                        tracing::warn!(%game_id, %match_id, ?err, "custom card playtest opening failed");
                        return unavailable();
                    }
                }
            }
            let Some(context_id) = context_id else {
                return fail(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "bot",
                    "Basic Bot is warming up. Try again in a moment.",
                );
            };
            let _ = config.wake_ai_runtime();
            success(PlaytestCustomCardResponse {
                match_id,
                game_id,
                context_id,
                room_id,
            })
        })
        .await
}

/// `GET /v1/custom-cards/{card}/decks`: list the owner's Open Play decks using this custom card.
pub(super) async fn card_decks(
    State(state): State<ApiState>,
    card_path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let card_id = match identifier(card_path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "card", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "read_custom_card_decks",
                    &json!({ "p_card_id": card_id }),
                )
            });
            relay_custom_rpc(result, StatusCode::OK)
        })
        .await
}

/// `PATCH /v1/custom-cards/{card}`: archive or restore a custom card.
pub(super) async fn patch(
    State(state): State<ApiState>,
    card_path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let card_id = match identifier(card_path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "card", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), 4096).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: PatchCustomCardRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match config.backend("spellwake-custom-card-patch") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "archive_custom_card_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": input.request_id,
                    "p_card_id": card_id,
                    "p_archived": input.archived,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => normalize_archive_custom_card_ack(data),
                Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
                _ => unavailable(),
            }
        })
        .await
}

/// `DELETE /v1/custom-cards/{card}`: hard-delete unreferenced custom card or archive if referenced.
pub(super) async fn delete(
    State(state): State<ApiState>,
    card_path: IdentifierPath,
    request: Request,
) -> Response {
    let card_id = match identifier(card_path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "card", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<DeleteCardQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let request_id = query.request_id.unwrap_or_else(Uuid::new_v4);
    if request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match config.backend("spellwake-custom-card-delete") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "delete_custom_card_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": request_id,
                    "p_card_id": card_id,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => success(data),
                Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
                _ => unavailable(),
            }
        })
        .await
}

/// `GET /v1/custom-cards/revisions/{revision}/art/{face}`: owner-only immutable binary art.
pub(super) async fn owner_art(
    State(state): State<ApiState>,
    path: Result<Path<(String, u8)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let (rev_raw, face_index) = match path {
        Ok(Path(pair)) => pair,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "art", "invalid"),
    };
    let Ok(revision_id) = crate::identifiers::parse(&rev_raw) else {
        return fail(StatusCode::BAD_REQUEST, "revision", "invalid");
    };
    if face_index > 1 {
        return fail(StatusCode::BAD_REQUEST, "face", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match config.backend("spellwake-custom-card-art") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<BinaryArtRow>, _> = backend.rpc(
                "read_custom_card_art_for_owner",
                &json!({
                    "p_actor": account_id,
                    "p_revision_id": revision_id,
                    "p_face_index": face_index,
                }),
            );
            binary_art_response(result)
        })
        .await
}

/// `GET /v1/custom-cards/revisions/{revision}/baked/{face}`: owner-only pre-baked card face image.
pub(super) async fn owner_baked_face(
    State(state): State<ApiState>,
    path: Result<Path<(String, u8)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let (rev_raw, face_index) = match path {
        Ok(Path(pair)) => pair,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "art", "invalid"),
    };
    let Ok(revision_id) = crate::identifiers::parse(&rev_raw) else {
        return fail(StatusCode::BAD_REQUEST, "revision", "invalid");
    };
    if face_index > 1 {
        return fail(StatusCode::BAD_REQUEST, "face", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match config.backend("spellwake-custom-card-baked-read") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<BinaryArtRow>, _> = backend.rpc(
                "read_custom_card_baked_face_for_owner",
                &json!({
                    "p_actor": account_id,
                    "p_revision_id": revision_id,
                    "p_face_index": face_index,
                }),
            );
            binary_art_response(result)
        })
        .await
}

/// `PUT /v1/custom-cards/revisions/{revision}/baked/{face}`: persist owner-rendered baked card face.
pub(super) async fn put_owner_baked_face(
    State(state): State<ApiState>,
    path: Result<Path<(String, u8)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let (rev_raw, face_index) = match path {
        Ok(Path(pair)) => pair,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "art", "invalid"),
    };
    let Ok(revision_id) = crate::identifiers::parse(&rev_raw) else {
        return fail(StatusCode::BAD_REQUEST, "revision", "invalid");
    };
    if face_index > 1 {
        return fail(StatusCode::BAD_REQUEST, "face", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_BAKED_FACE_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: PutBakedFaceRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    let validated = match validate_and_decode_baked_face_bytes(&input) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "art", "invalid"),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match config.backend("spellwake-custom-card-baked-write") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "upsert_custom_card_baked_face_for_owner",
                &json!({
                    "p_actor": account_id,
                    "p_revision_id": revision_id,
                    "p_face_index": face_index,
                    "p_mime_type": validated.mime_type,
                    "p_image_base64": validated.image_base64,
                    "p_image_sha256": validated.image_sha256,
                    "p_visual_signature": validated.visual_signature,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => success(data),
                Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
                _ => unavailable(),
            }
        })
        .await
}

/// `GET /v1/rooms/{room}/lent-decks/{deck}/face-art/{revision}`: guest-accessible lent face art.
pub(super) async fn lent_deck_face_art(
    State(state): State<ApiState>,
    path: Result<Path<(String, String, String)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let (room_raw, deck_raw, rev_raw) = match path {
        Ok(Path(triple)) => triple,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "art", "invalid"),
    };
    let (Ok(room_id), Ok(deck_id), Ok(rev_id)) = (
        crate::identifiers::parse(&room_raw),
        crate::identifiers::parse(&deck_raw),
        crate::identifiers::parse(&rev_raw),
    ) else {
        return fail(StatusCode::BAD_REQUEST, "art", "invalid");
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match config.backend("spellwake-lent-deck-art") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<BinaryArtRow>, _> = backend.rpc(
                "read_lent_deck_face_art",
                &json!({
                    "p_actor": account_id,
                    "p_room_id": room_id,
                    "p_deck_id": deck_id,
                    "p_custom_card_revision_id": rev_id,
                }),
            );
            binary_art_response(result)
        })
        .await
}

/// `GET /v1/games/{game}/custom-cards/{revision}?contextId={ctx}`: revealed in-match metadata.
pub(super) async fn match_revealed_card(
    State(state): State<ApiState>,
    path: Result<Path<(String, String)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Response {
    let (game_raw, rev_raw) = match path {
        Ok(Path(pair)) => pair,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "card", "invalid"),
    };
    let (Ok(game_id), Ok(rev_id)) = (
        crate::identifiers::parse(&game_raw),
        crate::identifiers::parse(&rev_raw),
    ) else {
        return fail(StatusCode::BAD_REQUEST, "card", "invalid");
    };
    let query = match Query::<ContextQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) if !q.context_id.is_nil() => q,
        _ => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match config.backend("spellwake-match-custom-card") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "read_revealed_match_custom_card",
                &json!({
                    "p_actor": account_id,
                    "p_game_id": game_id,
                    "p_context_id": query.context_id,
                    "p_custom_card_revision_id": rev_id,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => success(data),
                Ok(ApiResponse::Fail { data }) if data.contains_key("card") => {
                    fail(StatusCode::NOT_FOUND, "card", "unavailable")
                }
                Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
                _ => unavailable(),
            }
        })
        .await
}

/// `GET /v1/games/{game}/custom-cards/{revision}/art/{face}?contextId={ctx}`: revealed art bytes.
pub(super) async fn match_revealed_art(
    State(state): State<ApiState>,
    path: Result<Path<(String, String, u8)>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Response {
    let (game_raw, rev_raw, face_index) = match path {
        Ok(Path(triple)) => triple,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "art", "invalid"),
    };
    let (Ok(game_id), Ok(rev_id)) = (
        crate::identifiers::parse(&game_raw),
        crate::identifiers::parse(&rev_raw),
    ) else {
        return fail(StatusCode::BAD_REQUEST, "art", "invalid");
    };
    if face_index > 1 {
        return fail(StatusCode::BAD_REQUEST, "face", "invalid");
    }
    let query = match Query::<ContextQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) if !q.context_id.is_nil() => q,
        _ => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match config.backend("spellwake-match-custom-art") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<BinaryArtRow>, _> = backend.rpc(
                "read_revealed_match_custom_card_art",
                &json!({
                    "p_actor": account_id,
                    "p_game_id": game_id,
                    "p_context_id": query.context_id,
                    "p_custom_card_revision_id": rev_id,
                    "p_face_index": face_index,
                }),
            );
            binary_art_response(result)
        })
        .await
}

fn parse_vision_data_url(data_url: &str) -> Option<(&str, &str)> {
    let rest = data_url.strip_prefix("data:")?;
    let (mime, payload) = rest.split_once(";base64,")?;
    if !matches!(mime, "image/png" | "image/webp" | "image/jpeg") || payload.is_empty() {
        return None;
    }
    Some((mime, payload))
}

fn canonical_card_name(faces: &[CustomCardFaceRules]) -> String {
    let raw = if faces.len() == 2 {
        format!("{} // {}", faces[0].name.trim(), faces[1].name.trim())
    } else {
        faces
            .first()
            .map(|f| f.name.trim().to_owned())
            .unwrap_or_default()
    };
    raw.chars().take(120).collect::<String>().trim().to_owned()
}

fn binary_art_response(
    result: Result<ApiResponse<BinaryArtRow>, crate::backend::BackendError>,
) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => {
            if !matches!(data.mime_type.as_str(), "image/webp" | "image/png") {
                return unavailable();
            }
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(
                data.art_base64
                    .chars()
                    .filter(|c| !c.is_ascii_whitespace())
                    .collect::<String>(),
            ) else {
                return unavailable();
            };
            let Ok(content_type) = HeaderValue::from_str(&data.mime_type) else {
                return unavailable();
            };
            let mut resp = (StatusCode::OK, bytes).into_response();
            let headers = resp.headers_mut();
            headers.insert(header::CONTENT_TYPE, content_type);
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(IMMUTABLE_PRIVATE_ART_CACHE),
            );
            if let Ok(etag) = HeaderValue::from_str(&format!("\"{}\"", data.art_sha256)) {
                headers.insert(header::ETAG, etag);
            }
            resp
        }
        Ok(ApiResponse::Fail { data }) if data.contains_key("art") => {
            fail(StatusCode::NOT_FOUND, "art", "unavailable")
        }
        Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
        _ => unavailable(),
    }
}

fn relay_custom_rpc(
    result: Result<ApiResponse<Value>, ActorError>,
    success_status: StatusCode,
) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => {
            (success_status, Json(ApiResponse::Success { data })).into_response()
        }
        Ok(ApiResponse::Fail { data }) => map_custom_card_fail(data),
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(e) => actor_error(e),
    }
}

fn map_custom_card_fail(data: BTreeMap<String, String>) -> Response {
    if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") {
        return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
    }
    if data.len() == 1
        && data
            .get("supporter")
            .is_some_and(|v| v == "supporter_required")
    {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<Value>::Fail { data }),
        )
            .into_response();
    }
    if data.len() == 1 && data.get("card").is_some_and(|v| v == "unavailable") {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<Value>::Fail { data }),
        )
            .into_response();
    }
    if data.len() == 1
        && data
            .values()
            .next()
            .is_some_and(|v| matches!(v.as_str(), "invalid" | "unsupported"))
    {
        return (
            StatusCode::BAD_REQUEST,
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

/// Coerce the receipt-safe string `"true"` / `"false"` returned by
/// `app.archive_custom_card_command` back into the JSON boolean expected by
/// `customCardMutationAckSchema`, failing closed on unexpected values.
fn normalize_archive_custom_card_ack(mut data: Value) -> Response {
    let Some(obj) = data.as_object_mut() else {
        return unavailable();
    };
    if let Some(val) = obj.get("archived") {
        let coerced = match val {
            Value::Bool(b) => *b,
            Value::String(raw) if raw == "true" => true,
            Value::String(raw) if raw == "false" => false,
            _ => return unavailable(),
        };
        obj.insert("archived".to_string(), Value::Bool(coerced));
    }
    success(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn archive_ack_coerces_receipt_strings_and_fails_closed_on_malformed() {
        let ok_true = normalize_archive_custom_card_ack(json!({
            "resourceId": "11111111-1111-4111-8111-111111111111",
            "archived": "true"
        }));
        assert_eq!(ok_true.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&to_bytes(ok_true.into_body(), 4096).await.expect("body"))
                .expect("json");
        assert_eq!(body["data"]["archived"], Value::Bool(true));

        let ok_false = normalize_archive_custom_card_ack(json!({
            "resourceId": "11111111-1111-4111-8111-111111111111",
            "archived": "false"
        }));
        assert_eq!(ok_false.status(), StatusCode::OK);
        let body_false: Value =
            serde_json::from_slice(&to_bytes(ok_false.into_body(), 4096).await.expect("body"))
                .expect("json");
        assert_eq!(body_false["data"]["archived"], Value::Bool(false));

        for bad in [
            json!({"resourceId": "11111111-1111-4111-8111-111111111111", "archived": ""}),
            json!({"resourceId": "11111111-1111-4111-8111-111111111111", "archived": "yes"}),
            json!({"resourceId": "11111111-1111-4111-8111-111111111111", "archived": 1}),
            json!("not-an-object"),
        ] {
            let resp = normalize_archive_custom_card_ack(bad);
            assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
    }
}
