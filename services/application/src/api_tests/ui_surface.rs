//! Regression and contract tests for audit remediation and UI-surface completion routes.
use super::*;

#[test]
fn json_content_type_accepts_charset_and_rejects_ambiguous_headers() {
    let mut headers = HeaderMap::new();
    assert!(!is_json_content_type(&headers));
    for valid in [
        "application/json",
        "application/json; charset=utf-8",
        "APPLICATION/JSON; charset=UTF-8",
    ] {
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(valid));
        assert!(is_json_content_type(&headers), "expected valid: {valid}");
    }
    for invalid in [
        "text/plain",
        "application/json, text/plain",
        "application/json; invalid_param",
        "application/json; ",
    ] {
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(invalid));
        assert!(
            !is_json_content_type(&headers),
            "expected invalid: {invalid}"
        );
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.append(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    assert!(!is_json_content_type(&headers));
}

#[tokio::test]
async fn ui_surface_routes_relay_authenticated_rpc_and_enforce_boundaries() {
    let (token, _) = identity();
    let room_id = Uuid::new_v4();
    let account_id = Uuid::new_v4();
    let printing_id = Uuid::new_v4();

    let backend = Mock::new(vec![
        caller_step(
            "/rest/v1/rpc/read_room_game",
            &token,
            json!({
                "status": "success",
                "data": {
                    "state": "waiting",
                    "accountId": account_id,
                    "roomId": room_id,
                    "roomState": "lobby"
                }
            }),
        ),
        caller_step(
            "/rest/v1/rpc/read_my_patreon_status",
            &token,
            json!({
                "status": "success",
                "data": {
                    "accountId": account_id,
                    "linked": true,
                    "active": true,
                    "supporter": true,
                    "tier": { "id": Uuid::new_v4(), "name": "Mythic", "rank": 3 }
                }
            }),
        ),
        caller_step(
            "/rest/v1/rpc/read_card_metadata",
            &token,
            json!({
                "status": "success",
                "data": { "printings": [], "definitions": [] }
            }),
        ),
        caller_step(
            "/rest/v1/rpc/read_league_leaderboard",
            &token,
            json!({
                "status": "success",
                "data": {
                    "seasonId": null,
                    "formatId": null,
                    "offset": 0,
                    "total": 0,
                    "items": []
                }
            }),
        ),
    ]);
    let app = router(config(&backend.base));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/rooms/{room_id}/game"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(body(resp).await["data"]["state"], "waiting");

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/account/patreon")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(body(resp).await["data"]["supporter"], true);

    // Charset parameter on Content-Type is accepted across POST routes.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/catalogue/metadata")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
                .body(Body::from(
                    json!({"printingIds": [printing_id]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/league/leaderboard?limit=25")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    assert_eq!(backend.finish().len(), 4);
}

#[tokio::test]
async fn sensitive_unauthenticated_route_is_rate_limited_per_client_ip() {
    let backend = Mock::new(vec![]);
    let app = router(config(&backend.base));
    let mut saw_429 = false;
    for _ in 0..25 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/account/deletion/observe")
                    .header("fly-client-ip", "203.0.113.42")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            saw_429 = true;
            assert_eq!(
                body(resp).await,
                json!({"status": "fail", "data": {"rate": "limited"}})
            );
            break;
        }
    }
    assert!(
        saw_429,
        "expected 429 rate limit on repeated observe probes"
    );
    assert!(backend.finish().is_empty());
}

#[tokio::test]
async fn ram_handoff_rejects_unauthorized_and_foreign_deployment_without_a_write() {
    let backend = Mock::new(vec![]);
    let mut cfg = config(&backend.base);
    cfg.reconcile_secret = Some("a".repeat(64));
    let app = router(cfg);
    for (secret, status) in [("b", StatusCode::UNAUTHORIZED), ("a", StatusCode::CONFLICT)] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/internal/ram-handoff/{}", Uuid::new_v4()))
                    .header("x-spellwake-reconcile", secret.repeat(64))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    assert!(backend.finish().is_empty());
}

#[tokio::test]
async fn internal_reconcile_enforces_secret_and_runs_bounded_sweep() {
    let backend = Mock::new(vec![]);
    let unconfigured = router(config(&backend.base));
    let resp = unconfigured
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);

    let mut cfg = config(&backend.base);
    cfg.reconcile_secret = Some("a".repeat(64));
    let app = router(cfg);

    let bad = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header("x-spellwake-reconcile", "b".repeat(64))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"domains":[]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);

    let ok = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header("x-spellwake-reconcile", "a".repeat(64))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"domains":[]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let payload = body(ok).await;
    assert_eq!(payload["status"], "success");
    assert_eq!(payload["data"]["deletion"]["acknowledged"], 0);
}

#[tokio::test]
async fn automation_read_routes_enforce_auth_rfc3339_and_conflict_mapping() {
    let (token, mut session) = identity();
    let owner = Uuid::new_v4();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(owner);

    let backend = Mock::new(vec![
        caller_step(
            "/rest/v1/rpc/read_active_canlander_points",
            &token,
            json!({"status": "success", "data": {"contentDigest": "sha256:abc", "entries": []}}),
        ),
        caller_step(
            "/rest/v1/rpc/read_active_commander_bracket_manifest",
            &token,
            json!({"status": "success", "data": {"sourceDigest": "sha256:def", "gameChangerCount": 40}}),
        ),
        caller_step(
            "/rest/v1/rpc/read_collection_event_calendar",
            &token,
            json!({"status": "success", "data": {"occurrences": []}}),
        ),
        caller_step(
            "/rest/v1/rpc/read_active_canlander_points",
            &token,
            json!({"status": "fail", "data": {"account": "unavailable"}}),
        ),
    ]);
    let app = router(config(&backend.base));

    // Unauthenticated callers receive 401 before touching backend.
    for uri in [
        "/v1/formats/canadian-highlander/points",
        "/v1/formats/commander/brackets-manifest",
        "/v1/events/calendar",
    ] {
        let unauth = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }

    // Invalid RFC3339 query params fail with 400 before backend RPC.
    let bad_query = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/events/calendar?from=not-a-timestamp")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_query.status(), StatusCode::BAD_REQUEST);

    // Authenticated requests forward cleanly and return 200 OK.
    let cl = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/formats/canadian-highlander/points")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cl.status(), StatusCode::OK);
    assert_eq!(body(cl).await["data"]["contentDigest"], "sha256:abc");

    let br = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/formats/commander/brackets-manifest")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(br.status(), StatusCode::OK);
    assert_eq!(body(br).await["data"]["gameChangerCount"], 40);

    let cal = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/events/calendar?from=2026-11-01T00:00:00Z&until=2026-12-01T00:00:00Z")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cal.status(), StatusCode::OK);

    // `account: unavailable` maps to 409 Conflict.
    let conflict = app
        .oneshot(
            Request::builder()
                .uri("/v1/formats/canadian-highlander/points")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let _ = backend.finish();
}

#[tokio::test]
async fn internal_reconcile_validates_domains_deduplicates_and_respects_busy_lease() {
    // When lease acquisition returns `false`, duplicate domain requests deduplicate to ONE RPC
    // call and return cleanly with `skipped_busy`.
    let backend = Mock::new(vec![Step::json(
        "/rest/v1/rpc/acquire_automation_sync_lease",
        json!(false),
    )]);
    let mut cfg = config(&backend.base);
    cfg.reconcile_secret = Some("c".repeat(64));
    let app = router(cfg);

    let invalid = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header("x-spellwake-reconcile", "c".repeat(64))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"domains":["not_a_real_domain"]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let busy = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header("x-spellwake-reconcile", "c".repeat(64))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"domains":["scryfall_catalog","scryfall_catalog"]}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(busy.status(), StatusCode::OK);
    let payload = body(busy).await;
    assert_eq!(payload["status"], "success");
    assert_eq!(
        payload["data"]["syncResults"]["scryfall_catalog"]["status"],
        "skipped_lease_held"
    );
    assert_eq!(backend.finish().len(), 1);
}

#[tokio::test]
async fn internal_reconcile_runs_inline_canlander_before_dispatching_ai_pool() {
    let (sent, mut received) = tokio::sync::mpsc::channel(2);
    let backend = Mock::new_with_observer(
        vec![
            Step::json("/rest/v1/rpc/acquire_automation_sync_lease", json!(false)),
            Step::json("/rest/v1/rpc/acquire_automation_sync_lease", json!(false)),
        ],
        move |_| {
            sent.try_send(()).unwrap();
        },
    );
    let mut cfg = config(&backend.base);
    cfg.reconcile_secret = Some("d".repeat(64));
    let app = router(cfg);

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header("x-spellwake-reconcile", "d".repeat(64))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"domains":["canlander_points","ai_system_pool"]}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let payload = body(resp).await;
    assert_eq!(payload["status"], "success");
    assert_eq!(
        payload["data"]["syncResults"]["canlander_points"]["status"],
        "skipped_lease_held"
    );
    assert_eq!(
        payload["data"]["heavySyncDispatched"],
        json!(["ai_system_pool"])
    );

    // The API responds before the spawned AI pool task acquires its lease.
    for _ in 0..2 {
        tokio::time::timeout(std::time::Duration::from_secs(15), received.recv())
            .await
            .expect("lease request timed out")
            .expect("mock stopped before both leases were requested");
    }
    let requests = backend.finish();
    assert_eq!(requests.len(), 2);
    let first_body: Value = serde_json::from_slice(&requests[0].2).unwrap();
    let second_body: Value = serde_json::from_slice(&requests[1].2).unwrap();
    assert_eq!(first_body["p_domain"], "canlander_points");
    assert_eq!(second_body["p_domain"], "ai_system_pool");
}

static CRUCIBLE_OVERLAY_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn public_crucible_manifest_caches_and_absorbs_shared_ip_bursts() {
    let _overlay_guard = CRUCIBLE_OVERLAY_TEST_LOCK.lock().await;
    crate::crucible_format::invalidate_published_overlays();
    let calendar = "/rest/v1/rpc/read_upcoming_crucible_events";
    // Backend is only hit ONCE despite 200+ requests from the same shared NAT IP.
    let backend = Mock::new(vec![
        Step::json("/rest/v1/rpc/read_published_crucible_releases", json!([])),
        Step::json(
            calendar,
            json!([{
                "startsAt": "2027-02-02T01:00:00Z",
                "state": "scheduled",
                "myParticipantId": "must-not-leak"
            }]),
        ),
    ]);
    let app = router(config(&backend.base).with_read_cache(true));

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/formats/crucible")
                .header("x-forwarded-for", "198.51.100.42")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=60")
    );
    let payload = body(first).await;
    assert_eq!(payload["status"], "success");
    assert_eq!(payload["data"]["formatKey"], "crucible");
    assert_eq!(
        payload["data"]["upcomingEvents"],
        json!([{"startsAt": "2027-02-02T01:00:00Z", "state": "scheduled"}])
    );
    assert!(payload["data"].get("curatedDecks").is_none());
    assert!(payload["data"].get("description").is_none());
    assert!(payload["data"].get("paperPlay").is_none());
    assert!(payload["data"].get("upcomingBanUpdates").is_none());
    assert_eq!(
        payload["data"]["activeBlocks"][0]["rotatesOutAt"],
        "2027-07-01T00:00:00Z"
    );
    assert_eq!(
        payload["data"]["watchlist"]["entries"][0]["printingId"],
        "834b27a0-dfd7-4f96-8cde-cacac4b24acc"
    );
    assert_eq!(
        payload["data"]["activeSetCodes"],
        json!(["THS", "BNG", "JOU", "LRW", "MOR", "SHM", "EVE", "M11"])
    );
    assert_eq!(payload["data"]["banlist"]["entries"], json!([]));
    assert!(
        payload["data"]["watchlist"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["cardName"] == "Bitterblossom" && entry["priority"] == "critical")
    );
    assert_eq!(
        payload["data"]["watchlist"]["entries"][0]["cardName"],
        "Nykthos, Shrine to Nyx"
    );
    assert_eq!(
        payload["data"]["rotationQueue"][0]["rotatingOutSetCodes"],
        json!(["THS", "BNG", "JOU"])
    );
    assert_eq!(
        payload["data"]["rotationQueue"][0]["stayingSetCodes"],
        json!(["LRW", "MOR", "SHM", "EVE", "M11"])
    );
    assert_eq!(
        payload["data"]["rotationQueue"][0]["preliminaryWatchlist"]["removedWatchlist"][0]["cardName"],
        "Nykthos, Shrine to Nyx"
    );

    // 200 concurrent/shared-IP players behind one NAT IP all receive 200 OK from in-process cache.
    for _ in 0..200 {
        let burst = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/formats/crucible")
                    .header("x-forwarded-for", "198.51.100.42")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(burst.status(), StatusCode::OK);
        assert_eq!(
            burst
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=60")
        );
    }

    let other_ip = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/formats/crucible")
                .header("x-forwarded-for", "198.51.100.43")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(other_ip.status(), StatusCode::OK);
    assert_eq!(
        body(other_ip).await["data"]["upcomingEvents"],
        json!([{"startsAt": "2027-02-02T01:00:00Z", "state": "scheduled"}])
    );
    // Only the initial cold fill touched Supabase (1 overlay + 1 calendar RPC).
    assert_eq!(backend.finish().len(), 2);
}

#[tokio::test]
async fn public_crucible_manifest_serves_stale_entry_on_backend_error() {
    let _overlay_guard = CRUCIBLE_OVERLAY_TEST_LOCK.lock().await;
    crate::crucible_format::invalidate_published_overlays();
    let mut failing_calendar = Step::json("/rest/v1/rpc/read_upcoming_crucible_events", json!({}));
    failing_calendar.status = 500;
    let backend = Mock::new(vec![
        Step::json("/rest/v1/rpc/read_published_crucible_releases", json!([])),
        failing_calendar,
    ]);
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    // Seed a stale (expired fresh_until, valid stale_until) manifest entry.
    state.read_cache.put_crucible_manifest_with_ttl(
        json!({
            "formatKey": "crucible",
            "upcomingEvents": [{"startsAt": "2027-03-01T00:00:00Z", "state": "open"}]
        }),
        std::time::Duration::from_millis(1),
        std::time::Duration::from_secs(600),
    );
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    let app = router_with_state(state);

    let resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/formats/crucible")
                .header("x-forwarded-for", "198.51.100.77")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=60")
    );
    let payload = body(resp).await;
    assert_eq!(
        payload["data"]["upcomingEvents"],
        json!([{"startsAt": "2027-03-01T00:00:00Z", "state": "open"}])
    );
    assert_eq!(backend.finish().len(), 2);
}

#[tokio::test]
async fn custom_card_standardize_returns_200_with_deterministic_result_without_llm() {
    let (token, mut session) = identity();
    let owner = Uuid::new_v4();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(owner);

    let backend = Mock::new(vec![
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step("/rest/v1/rpc/read_current_session", &token, session),
    ]);
    let app = router(config(&backend.base));

    // Deterministic phrasing normalization succeeds with 200 OK even without an LLM backend.
    let playable_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/custom-cards/standardize")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "layout": "normal",
                        "rarity": "common",
                        "faces": [{
                            "name": "Quick Bolt",
                            "manaCost": "{R}",
                            "typeLine": "Instant",
                            "oracleText": "Quick Bolt deals 3 damage to target creature or player."
                        }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(playable_resp.status(), StatusCode::OK);
    let playable_body = body(playable_resp).await;
    assert_eq!(playable_body["status"], "success");
    assert_eq!(playable_body["data"]["usedAi"], false);
    assert_eq!(playable_body["data"]["playable"], true);

    // Non-playable card still returns 200 OK (never 503) with deterministic compile report.
    let unplayable_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/custom-cards/standardize")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "layout": "normal",
                        "rarity": "rare",
                        "faces": [{
                            "name": "Mystery Relic",
                            "manaCost": "{3}",
                            "typeLine": "Artifact",
                            "oracleText": "Do a secret backflip across the room and high-five everyone."
                        }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unplayable_resp.status(), StatusCode::OK);
    let unplayable_body = body(unplayable_resp).await;
    assert_eq!(unplayable_body["status"], "success");
    assert_eq!(unplayable_body["data"]["usedAi"], false);
    assert_eq!(unplayable_body["data"]["playable"], false);
    assert!(unplayable_body["data"]["failureReason"].is_string());
    assert_eq!(backend.finish().len(), 2);
}

#[tokio::test]
async fn internal_reconcile_deletion_sweep_handles_empty_work_and_backend_errors() {
    let actor = Uuid::new_v4();
    let target = Uuid::new_v4();
    let mut failing_page = Step::json("/rest/v1/rpc/read_deletion_account_page", json!({}));
    failing_page.status = 500;

    let backend = Mock::new(vec![
        // Sweep 1: empty deletion queue.
        Step::json(
            "/rest/v1/rpc/read_deletion_account_page",
            json!({"items": [], "nextCursor": null}),
        ),
        // Sweep 2: one pending account with one trade cleanup, then empty tail page.
        Step::json(
            "/rest/v1/rpc/read_deletion_account_page",
            json!({"items": [actor], "nextCursor": actor}),
        ),
        Step::json(
            "/rest/v1/rpc/read_account_retirement_work",
            json!({"accountId": actor, "state": "pending"}),
        ),
        Step::json(
            "/rest/v1/rpc/read_deletion_work",
            json!([{"kind": "trade", "id": target}]),
        ),
        Step::json(
            "/rest/v1/rpc/cancel_deletion_work",
            json!({"status": "success", "data": {"resourceId": target}}),
        ),
        Step::json(
            "/rest/v1/rpc/retire_account",
            json!({"status": "success", "data": {"accountId": actor, "state": "waiting"}}),
        ),
        Step::json(
            "/rest/v1/rpc/read_deletion_account_page",
            json!({"items": [], "nextCursor": null}),
        ),
        // Sweep 3: backend failure on read_deletion_account_page records deletion.errors=1 cleanly.
        failing_page,
    ]);
    let mut cfg = config(&backend.base);
    cfg.reconcile_secret = Some("e".repeat(64));
    let app = router(cfg);

    let send_reconcile = || {
        app.clone().oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/internal/reconcile")
                .header("x-spellwake-reconcile", "e".repeat(64))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"domains":["deletion"]}"#))
                .unwrap(),
        )
    };

    let empty = send_reconcile().await.unwrap();
    assert_eq!(empty.status(), StatusCode::OK);
    let empty_body = body(empty).await;
    assert_eq!(empty_body["data"]["deletion"]["acknowledged"], 0);
    assert_eq!(empty_body["data"]["deletion"]["errors"], 0);

    let processed = send_reconcile().await.unwrap();
    assert_eq!(processed.status(), StatusCode::OK);
    let processed_body = body(processed).await;
    assert_eq!(processed_body["data"]["deletion"]["acknowledged"], 1);
    assert_eq!(processed_body["data"]["deletion"]["errors"], 0);

    let errored = send_reconcile().await.unwrap();
    assert_eq!(errored.status(), StatusCode::OK);
    let errored_body = body(errored).await;
    assert_eq!(errored_body["data"]["deletion"]["acknowledged"], 0);
    assert_eq!(errored_body["data"]["deletion"]["errors"], 1);

    assert_eq!(backend.finish().len(), 8);
}
