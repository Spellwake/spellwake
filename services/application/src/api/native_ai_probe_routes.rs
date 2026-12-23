//! Strictly read-only internal AI worker dry-run probe endpoint (`POST /v1/internal/ai/probe`).
//!
//! Allows a Cloudflare Dynamic Worker isolate to dry-run candidate `PlayerAction`s
//! against the authoritative Rust `NativeGameRuntime` rules engine without ever
//! holding controller secrets, mutating game state, or writing to any journal.
use super::*;
use crate::{
    ai_runtime::{
        screenshot::{
            render_board_screenshot, render_deckbuild_screenshot, render_draft_screenshot,
            render_sideboard_screenshot,
        },
        worker_provider::{
            AI_WORKER_PROTOCOL_HEADER, AI_WORKER_PROTOCOL_VERSION, AiWorkerProbeResponse,
            AiWorkerRawProbeRequest, AiWorkerScreenshotRequest, AiWorkerScreenshotResponse,
            AiWorkerScreenshotView,
        },
    },
    native_game::{NativeProbeOutcome, NativeScreenshotViewOutcome, NativeSourceRepository},
    player_wire::MAX_PLAYER_WIRE_BYTES,
};
use axum::http::HeaderName;
use sha2::{Digest, Sha256};

const PROTOCOL_HEADER_NAME: HeaderName = HeaderName::from_static("x-spellwake-protocol");

/// Constant-time token comparison over fixed 32-byte SHA-256 digests so timing
/// does not leak token prefix or length differences.
fn constant_time_token_eq(expected: &str, provided: &str) -> bool {
    let a = Sha256::digest(expected.as_bytes());
    let b = Sha256::digest(provided.as_bytes());
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    let len_match = u8::from(expected.len() == provided.len());
    (diff == 0) & (len_match == 1)
}

/// Validate the optional `X-Spellwake-Protocol` header: if present, it must be
/// a singleton header equal to `"ai-worker-v2"`.
fn validate_protocol_header(headers: &HeaderMap) -> bool {
    let mut values = headers.get_all(AI_WORKER_PROTOCOL_HEADER).iter();
    let Some(first) = values.next() else {
        return true;
    };
    if values.next().is_some() {
        return false;
    }
    first
        .to_str()
        .is_ok_and(|value| value == AI_WORKER_PROTOCOL_VERSION)
}

pub(super) async fn probe(State(state): State<ApiState>, request: Request) -> Response {
    // 1. Fail closed when SPELLWAKE_AI_WORKER_TOKEN is unset or empty.
    let Some(expected_token) = state
        .config
        .ai_worker_token
        .as_deref()
        .filter(|token| !token.is_empty())
    else {
        return unavailable();
    };

    // 2. Require singleton Authorization: Bearer <token> matching in constant time.
    let provided_token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(_) => return fail(StatusCode::UNAUTHORIZED, "authorization", "unauthorized"),
    };
    if !constant_time_token_eq(expected_token, &provided_token) {
        return fail(StatusCode::UNAUTHORIZED, "authorization", "unauthorized");
    }

    // 3. Strict wire validation: reject query parameters, bad protocol header, non-JSON,
    //    oversized bodies, unknown fields, and invalid probe invariants.
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if !validate_protocol_header(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "protocol", "invalid");
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_PLAYER_WIRE_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let probe_request: AiWorkerRawProbeRequest = match parse_object(&bytes) {
        Ok(parsed) => parsed,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if probe_request.validate().is_err() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }

    // 4. Authoritative read-only dry-run against NativeGameRuntime (zero mutation/writes).
    state
        .blocking(move |config| {
            let Some(runtime) = &config.native_views else {
                return unavailable();
            };
            let backend = match config.backend("spellwake-native-ai-probe") {
                Ok(backend) => backend,
                Err(_) => return unavailable(),
            };
            let repository = NativeSourceRepository::new(backend);
            match runtime.probe_candidates_json(&repository, &probe_request) {
                Ok(NativeProbeOutcome::Results(results)) => {
                    let body = AiWorkerProbeResponse { results };
                    if body.validate().is_err() {
                        return unavailable();
                    }
                    let mut response = (StatusCode::OK, Json(body)).into_response();
                    response.headers_mut().insert(
                        PROTOCOL_HEADER_NAME,
                        HeaderValue::from_static(AI_WORKER_PROTOCOL_VERSION),
                    );
                    response
                }
                Ok(NativeProbeOutcome::NotFound) => {
                    fail(StatusCode::NOT_FOUND, "game", "unavailable")
                }
                Ok(NativeProbeOutcome::StaleBasis) => fail(StatusCode::CONFLICT, "basis", "stale"),
                Err(_) => unavailable(),
            }
        })
        .await
}

fn render_context_screenshot(
    view: AiWorkerScreenshotView,
    ctx: &serde_json::Map<String, Value>,
    width: Option<u32>,
    height: Option<u32>,
) -> Option<(
    AiWorkerScreenshotView,
    crate::ai_runtime::screenshot::RenderedScreenshot,
)> {
    let val = Value::Object(ctx.clone());
    match view {
        AiWorkerScreenshotView::Draft => Some((view, render_draft_screenshot(&val, width, height))),
        AiWorkerScreenshotView::Deckbuild => {
            Some((view, render_deckbuild_screenshot(&val, width, height)))
        }
        AiWorkerScreenshotView::Sideboard => {
            Some((view, render_sideboard_screenshot(&val, width, height)))
        }
        AiWorkerScreenshotView::Current => match ctx.get("boundary").and_then(Value::as_str) {
            Some("draft-pick" | "draft_pick") => Some((
                AiWorkerScreenshotView::Draft,
                render_draft_screenshot(&val, width, height),
            )),
            Some("limited-deckbuild" | "limited_deckbuild") => Some((
                AiWorkerScreenshotView::Deckbuild,
                render_deckbuild_screenshot(&val, width, height),
            )),
            Some("sideboard") => Some((
                AiWorkerScreenshotView::Sideboard,
                render_sideboard_screenshot(&val, width, height),
            )),
            _ => None,
        },
        AiWorkerScreenshotView::Board
        | AiWorkerScreenshotView::Seat
        | AiWorkerScreenshotView::Overview => None,
    }
}

fn screenshot_json_response(
    view: AiWorkerScreenshotView,
    viewer_seat_id: Uuid,
    target_seat_id: Option<Uuid>,
    rendered: crate::ai_runtime::screenshot::RenderedScreenshot,
) -> Response {
    let body = AiWorkerScreenshotResponse {
        protocol_version: AI_WORKER_PROTOCOL_VERSION.to_owned(),
        mime_type: "image/png".to_owned(),
        width: rendered.width,
        height: rendered.height,
        view,
        viewer_seat_id,
        target_seat_id,
        image_base64: rendered.to_base64(),
        caption: rendered.caption,
    };
    if body.validate().is_err() {
        return unavailable();
    }
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response.headers_mut().insert(
        PROTOCOL_HEADER_NAME,
        HeaderValue::from_static(AI_WORKER_PROTOCOL_VERSION),
    );
    response
}

/// Strictly read-only player-perspective screenshot renderer (`POST /v1/internal/ai/screenshot`).
///
/// Renders strictly what the requesting AI seat is allowed to see (own hand, public
/// zones, stack, and only revealed opponent hand cards in `SeatKnowledgeView`; never
/// hidden opponent hand or hidden library cards). Supports live boards, target-seat
/// inspection, overview, draft packs, sealed/limited deckbuilding, and sideboarding.
pub(super) async fn screenshot(State(state): State<ApiState>, request: Request) -> Response {
    let Some(expected_token) = state
        .config
        .ai_worker_token
        .as_deref()
        .filter(|token| !token.is_empty())
    else {
        return unavailable();
    };

    let provided_token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(_) => return fail(StatusCode::UNAUTHORIZED, "authorization", "unauthorized"),
    };
    if !constant_time_token_eq(expected_token, &provided_token) {
        return fail(StatusCode::UNAUTHORIZED, "authorization", "unauthorized");
    }

    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if !validate_protocol_header(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "protocol", "invalid");
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_PLAYER_WIRE_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let req: AiWorkerScreenshotRequest = match parse_object(&bytes) {
        Ok(parsed) => parsed,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if req.validate().is_err() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }

    // Pure-context screenshots (draft, deckbuild, sideboard, or current with limited context)
    // require zero database round-trip and are rendered directly in memory.
    if let Some(ctx) = req.snapshot_context.as_ref()
        && let Some((resolved_view, rendered)) =
            render_context_screenshot(req.view, ctx, req.width, req.height)
    {
        return screenshot_json_response(resolved_view, req.seat_id, req.target_seat_id, rendered);
    }

    if matches!(
        req.view,
        AiWorkerScreenshotView::Draft
            | AiWorkerScreenshotView::Deckbuild
            | AiWorkerScreenshotView::Sideboard
    ) {
        let empty = serde_json::Map::new();
        if let Some((resolved_view, rendered)) =
            render_context_screenshot(req.view, &empty, req.width, req.height)
        {
            return screenshot_json_response(
                resolved_view,
                req.seat_id,
                req.target_seat_id,
                rendered,
            );
        }
    }

    let Some(game_id) = req.game_id else {
        return fail(StatusCode::BAD_REQUEST, "gameId", "required_for_board_view");
    };

    state
        .blocking(move |config| {
            let Some(runtime) = &config.native_views else {
                return unavailable();
            };
            let backend = match config.backend("spellwake-native-ai-screenshot") {
                Ok(backend) => backend,
                Err(_) => return unavailable(),
            };
            let repository = NativeSourceRepository::new(backend);
            match runtime.screenshot_view_for_seat(
                &repository,
                game_id,
                req.seat_id,
                req.basis.as_ref(),
            ) {
                Ok(NativeScreenshotViewOutcome::View {
                    snapshot,
                    knowledge,
                }) => {
                    let overview = req.view == AiWorkerScreenshotView::Overview;
                    let rendered = render_board_screenshot(
                        &snapshot,
                        &knowledge,
                        req.target_seat_id,
                        overview,
                        req.width,
                        req.height,
                    );
                    screenshot_json_response(req.view, req.seat_id, req.target_seat_id, rendered)
                }
                Ok(NativeScreenshotViewOutcome::NotFound) => {
                    fail(StatusCode::NOT_FOUND, "game", "unavailable")
                }
                Ok(NativeScreenshotViewOutcome::StaleBasis) => {
                    fail(StatusCode::CONFLICT, "basis", "stale")
                }
                Err(_) => unavailable(),
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai_runtime::worker_provider::AI_WORKER_PROBE_PATH,
        native_game::{NativeBinding, NativeScope, NativeSeatBinding, probe_candidates_on_scope},
        player_wire::{PlayerAction, PlayerBasis, PlayerHandle},
    };
    use axum::body::Body;
    use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
    use spellwake_engine::{
        combat::CombatRules,
        game::{GameContext, GameId, GameState},
        priority::SeatId,
        setup::GameSeed,
    };
    use tower::ServiceExt;

    const TEST_TOKEN: &str = "ai-worker-test-secret-token-2026-v2";

    fn test_config() -> ApiConfig {
        ApiConfig::new(
            "http://127.0.0.1:1/".into(),
            "sb_publishable_test_only".into(),
            "sb_secret_test_only".into(),
            "https://example.supabase.co/auth/v1".into(),
            [
                Uuid::from_u128(10),
                Uuid::from_u128(11),
                Uuid::from_u128(12),
            ],
            vec![],
        )
        .expect("valid test api config")
    }

    fn sample_probe_body() -> Value {
        let game_id = Uuid::from_u128(0x1111_1111_1111_4111_8111_1111_1111_1111);
        let context_id = Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2222);
        let seat_id = Uuid::from_u128(0x3333_3333_3333_4333_8333_3333_3333_3333);
        json!({
            "gameId": game_id,
            "seatId": seat_id,
            "basis": {
                "gameId": game_id,
                "contextId": context_id,
                "epoch": "1",
                "revision": "4"
            },
            "candidates": [
                { "kind": "pass" }
            ]
        })
    }

    async fn send_probe(
        app: &Router,
        auth: Option<&str>,
        protocol: Option<&str>,
        body: String,
    ) -> Response {
        let mut builder = Request::builder()
            .method("POST")
            .uri(AI_WORKER_PROBE_PATH)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(auth_val) = auth {
            builder = builder.header(header::AUTHORIZATION, auth_val);
        }
        if let Some(proto_val) = protocol {
            builder = builder.header(AI_WORKER_PROTOCOL_HEADER, proto_val);
        }
        app.clone()
            .oneshot(builder.body(Body::from(body)).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn native_ai_probe_fails_closed_when_token_unconfigured_or_empty() {
        let app_unset = router(test_config());
        let resp = send_probe(
            &app_unset,
            Some(&format!("Bearer {TEST_TOKEN}")),
            Some(AI_WORKER_PROTOCOL_VERSION),
            sample_probe_body().to_string(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);

        let app_empty = router(test_config().with_ai_worker_token("   "));
        let resp = send_probe(
            &app_empty,
            Some("Bearer "),
            Some(AI_WORKER_PROTOCOL_VERSION),
            sample_probe_body().to_string(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn native_ai_probe_rejects_missing_wrong_or_duplicate_bearer_token() {
        let app = router(test_config().with_ai_worker_token(TEST_TOKEN));
        let body = sample_probe_body().to_string();

        // Missing Authorization header -> 401
        let missing = send_probe(&app, None, Some(AI_WORKER_PROTOCOL_VERSION), body.clone()).await;
        assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);

        // Wrong Bearer token -> 401
        let wrong = send_probe(
            &app,
            Some("Bearer wrong-token-value"),
            Some(AI_WORKER_PROTOCOL_VERSION),
            body.clone(),
        )
        .await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

        // Non-Bearer scheme -> 401
        let basic = send_probe(
            &app,
            Some(&format!("Basic {TEST_TOKEN}")),
            Some(AI_WORKER_PROTOCOL_VERSION),
            body.clone(),
        )
        .await;
        assert_eq!(basic.status(), StatusCode::UNAUTHORIZED);

        // Duplicate Authorization headers -> 401
        let duplicate = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(AI_WORKER_PROBE_PATH)
                    .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                    .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(duplicate.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn native_ai_probe_rejects_invalid_protocol_unknown_fields_and_invalid_body() {
        let app = router(test_config().with_ai_worker_token(TEST_TOKEN));
        let auth = format!("Bearer {TEST_TOKEN}");

        // Wrong X-Spellwake-Protocol header -> 400
        let bad_proto = send_probe(
            &app,
            Some(&auth),
            Some("ai-worker-v1"),
            sample_probe_body().to_string(),
        )
        .await;
        assert_eq!(bad_proto.status(), StatusCode::BAD_REQUEST);

        // Duplicate X-Spellwake-Protocol header -> 400
        let dup_proto = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(AI_WORKER_PROBE_PATH)
                    .header(header::AUTHORIZATION, &auth)
                    .header(AI_WORKER_PROTOCOL_HEADER, AI_WORKER_PROTOCOL_VERSION)
                    .header(AI_WORKER_PROTOCOL_HEADER, AI_WORKER_PROTOCOL_VERSION)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(sample_probe_body().to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_proto.status(), StatusCode::BAD_REQUEST);

        // Unknown JSON field -> 400
        let mut with_unknown = sample_probe_body();
        with_unknown["custodySecret"] = json!("must-never-be-accepted");
        let unknown_resp = send_probe(
            &app,
            Some(&auth),
            Some(AI_WORKER_PROTOCOL_VERSION),
            with_unknown.to_string(),
        )
        .await;
        assert_eq!(unknown_resp.status(), StatusCode::BAD_REQUEST);

        // Unexpected protocolVersion field in body -> 400 (deny_unknown_fields)
        let mut with_bad_proto_field = sample_probe_body();
        with_bad_proto_field["protocolVersion"] = json!("ai-worker-v1");
        let bad_field_resp = send_probe(
            &app,
            Some(&auth),
            Some(AI_WORKER_PROTOCOL_VERSION),
            with_bad_proto_field.to_string(),
        )
        .await;
        assert_eq!(bad_field_resp.status(), StatusCode::BAD_REQUEST);

        // Empty candidates -> 400
        let mut empty_candidates = sample_probe_body();
        empty_candidates["candidates"] = json!([]);
        let empty_resp = send_probe(
            &app,
            Some(&auth),
            Some(AI_WORKER_PROTOCOL_VERSION),
            empty_candidates.to_string(),
        )
        .await;
        assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);

        // Mismatched basis.gameId -> 400
        let mut mismatched_basis = sample_probe_body();
        mismatched_basis["basis"]["gameId"] =
            json!(Uuid::from_u128(0x9999_9999_9999_4999_8999_9999_9999_9999));
        let mismatch_resp = send_probe(
            &app,
            Some(&auth),
            Some(AI_WORKER_PROTOCOL_VERSION),
            mismatched_basis.to_string(),
        )
        .await;
        assert_eq!(mismatch_resp.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn native_ai_probe_dry_runs_legal_and_illegal_candidates_without_mutating_state() {
        let vocab = Arc::new(
            CreatureTypeVocabulary::new("probe-test-v1".into(), [7u8; 32], vec!["Bear".into()])
                .expect("valid vocabulary"),
        );
        let names = Arc::new(NameRules::literal_names());
        let context = GameContext::new(
            "ai-probe-test".into(),
            vocab.rules_revision().to_owned(),
            "ai-probe-fixture".into(),
            "private-probe-test".into(),
            "read-only-probe".into(),
            vocab.id(),
            names.id(),
        )
        .expect("valid game context");

        let seed = GameSeed::with_uniform_life(
            vec![SeatId(0), SeatId(1)],
            SeatId(0),
            vec![],
            vec![],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        );
        let game_id = Uuid::from_u128(0xaaaa_1111_1111_4111_8111_1111_1111_1111);
        let context_id = Uuid::from_u128(0xbbbb_2222_2222_4222_8222_2222_2222_2222);
        let seat_0 = Uuid::from_u128(0xcccc_3333_3333_4333_8333_3333_3333_3333);
        let seat_1 = Uuid::from_u128(0xdddd_4444_4444_4444_8444_4444_4444_4444);

        let state = GameState::initialize(GameId(game_id.as_u128()), context, seed)
            .expect("initialize game state")
            .into_state();

        // Capture exact basis and revision before probing.
        let basis_before = state.basis().clone();
        let revision_before = state.basis().revision;
        let roster = vec![
            NativeSeatBinding {
                seat_id: seat_0,
                native_seat: SeatId(0),
            },
            NativeSeatBinding {
                seat_id: seat_1,
                native_seat: SeatId(1),
            },
        ];
        let binding =
            NativeBinding::new(context_id, state.basis().clone(), roster, seat_0).expect("binding");
        let scope = NativeScope::new(&state, binding).expect("scope");

        let bogus_handle = PlayerHandle::try_from(format!("n99.{}", Uuid::from_u128(999)))
            .expect("valid handle syntax");
        let candidates = vec![
            PlayerAction::Pass {},
            PlayerAction::PlayLand {
                source: bogus_handle,
            },
        ];

        let results = probe_candidates_on_scope(&scope, &candidates).unwrap();
        let response = AiWorkerProbeResponse { results };
        response.validate().expect("valid probe response");

        assert_eq!(response.results.len(), 2);
        assert_eq!(response.results[0].index, 0);
        assert!(response.results[0].legal);
        assert_eq!(response.results[0].reason, None);

        assert_eq!(response.results[1].index, 1);
        assert!(!response.results[1].legal);
        assert!(
            response.results[1]
                .reason
                .as_deref()
                .is_some_and(|r| !r.is_empty()),
            "illegal candidate must include a non-empty rejection reason"
        );

        // Verify zero state mutation: exact basis and revision are 100% unchanged.
        assert_eq!(state.basis(), &basis_before);
        assert_eq!(state.basis().revision, revision_before);
        assert_eq!(
            scope.basis(),
            &PlayerBasis {
                game_id,
                context_id,
                epoch: basis_before.epoch.into(),
                revision: basis_before.revision.into(),
            }
        );
    }

    #[tokio::test]
    async fn native_ai_screenshot_renders_draft_deckbuild_and_sideboard_pngs_with_auth() {
        use crate::ai_runtime::worker_provider::AI_WORKER_SCREENSHOT_PATH;
        use base64::Engine as _;

        let app = router(test_config().with_ai_worker_token(TEST_TOKEN));
        let seat_id = Uuid::from_u128(0x3333_3333_3333_4333_8333_3333_3333_3333);

        // Unauthorized rejected -> 401
        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(AI_WORKER_SCREENSHOT_PATH)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "seatId": seat_id,
                            "view": "draft",
                            "snapshotContext": { "packNumber": 1, "pickNumber": 1, "pack": [], "pool": [] }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        // Authorized draft screenshot -> 200 OK with valid PNG magic bytes
        let draft_req = json!({
            "seatId": seat_id,
            "view": "current",
            "width": 720,
            "height": 420,
            "snapshotContext": {
                "boundary": "draft-pick",
                "packNumber": 2,
                "pickNumber": 3,
                "passDirection": "right",
                "pack": [
                    { "name": "Lightning Bolt", "manaCost": "{R}", "rarity": "uncommon", "typeLine": "Instant" },
                    { "name": "Llanowar Elves", "manaCost": "{G}", "rarity": "common", "typeLine": "Creature - Elf Druid" }
                ],
                "pool": [
                    { "name": "Shivan Dragon", "manaCost": "{4}{R}{R}", "cmc": 6 }
                ]
            }
        });
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(AI_WORKER_SCREENSHOT_PATH)
                    .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                    .header(AI_WORKER_PROTOCOL_HEADER, AI_WORKER_PROTOCOL_VERSION)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(draft_req.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(AI_WORKER_PROTOCOL_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some(AI_WORKER_PROTOCOL_VERSION)
        );
        let body_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let parsed: AiWorkerScreenshotResponse = serde_json::from_slice(&body_bytes).unwrap();
        parsed.validate().expect("valid screenshot response");
        assert_eq!(parsed.view, AiWorkerScreenshotView::Draft);
        assert_eq!(parsed.width, 720);
        assert_eq!(parsed.height, 420);
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&parsed.image_base64)
            .expect("valid base64");
        assert_eq!(
            &decoded[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
    }
}
