//! Bounded shared-read cache behavior: verified-caller gating, per-card partial
//! hit caching, stale-while-revalidate supply shop, selective invalidation, and
//! private custom-card exclusion.
use super::*;

fn active_identity() -> (String, Value) {
    let (token, mut session) = identity();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(Uuid::new_v4());
    (token, session)
}

fn catalogue_identity() -> (String, Value) {
    let (token, mut session) = active_identity();
    session["data"]["publicFormats"] = json!(["standard"]);
    (token, session)
}

fn catalogue_fill(mut page: Value, scope: &Value) -> Value {
    page["data"]["publicFormats"] = scope.clone();
    page
}

fn lobby_reply(session: &Value, shared: bool, projection: Value) -> Value {
    json!({"status":"success","data":{"session":session["data"],"version":"a".repeat(64),"shared":shared,"projection":projection}})
}

#[test]
fn saturated_general_pool_skips_cancelled_queue_and_keeps_lobby_reads_running() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let (token, session) = active_identity();
        let directory = json!({"status":"success","data":{"events":[]}});
        let backend = Mock::new(vec![
            caller_step(
                "/rest/v1/rpc/read_my_directory_projection",
                &token,
                lobby_reply(&session, true, Value::Null),
            ),
            caller_step(
                "/rest/v1/rpc/read_my_directory_projection",
                &token,
                lobby_reply(&session, true, directory["data"].clone()),
            ),
        ]);
        let mut state = ApiState::new(config(&backend.base).with_read_cache(true));
        state.resources.permits = Arc::new(Semaphore::new(1));
        let app = router_with_state(state.clone());
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let busy = tokio::task::spawn_blocking(move || {
            started.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
        });
        ready.await.unwrap();

        // Fill both the sole blocking worker and the general admission slot.
        let (ran, mut observed) = tokio::sync::oneshot::channel();
        let mut queued = Box::pin(state.blocking_value(move |_| ran.send(())));
        assert!(futures::poll!(&mut queued).is_pending());
        assert_eq!(state.permits.available_permits(), 0);
        let response =
            tokio::time::timeout(Duration::from_secs(3), poll(&app, &token, "/v1/events"))
                .await
                .unwrap();
        assert_eq!(body(response).await, directory);

        drop(queued);
        assert_eq!(state.permits.available_permits(), 1);
        assert_eq!(
            observed.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        );
        release.send(()).unwrap();
        busy.await.unwrap();
        // Drain the queue behind the cancelled job and prove the slot is reusable.
        assert_eq!(state.blocking_value(|_| 42).await, Ok(42));
        assert_eq!(backend.finish().len(), 2);
    });
}

#[tokio::test]
async fn session_shares_only_in_flight_checks_and_revocation_evicts_verified_actor() {
    let (token, session) = active_identity();
    let denied = json!({"status":"fail","data":{"session":"unauthorized"}});
    let path = "/rest/v1/rpc/read_current_session";
    let backend = Mock::new(vec![
        caller_step(path, &token, session.clone()),
        caller_step(path, &token, denied.clone()),
        caller_step(path, &token, denied.clone()),
    ]);
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    let app = router_with_state(state.clone());
    for (status, expected) in [
        (StatusCode::OK, session),
        (StatusCode::UNAUTHORIZED, denied),
    ] {
        if status == StatusCode::UNAUTHORIZED {
            state.read_cache.record_actor(
                &token,
                &RequestActor::for_test(Some(Uuid::new_v4()), u64::MAX),
            );
            assert!(state.read_cache.cached_account_id(&token).is_some());
        }
        // Poll all subscribers on this thread before letting the worker run.
        let mut callers = (0..16)
            .map(|_| Box::pin(poll(&app, &token, "/v1/session")))
            .collect::<Vec<_>>();
        for caller in &mut callers {
            assert!(futures::poll!(caller).is_pending());
        }
        // The initial request can go away without abandoning its followers.
        drop(callers.remove(0));
        for response in futures::future::join_all(callers).await {
            assert_eq!(response.status(), status);
            assert_eq!(body(response).await, expected);
        }
        assert!(state.read_cache.cached_account_id(&token).is_none());
    }
    assert_eq!(
        poll(&app, &token, "/v1/session").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        poll(&app, "invalid", "/v1/session").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(backend.finish().len(), 3);
}

#[tokio::test]
async fn remote_revocation_during_session_response_cannot_authorize_warm_history() {
    let (token, session) = active_identity();
    let id = session["data"]["accountId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let path = "/rest/v1/rpc/read_current_session";
    let (entered, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let entered = Mutex::new(Some(entered));
    let mut delayed = caller_step(path, &token, session.clone());
    delayed.reply = Some(Box::new(move |_| {
        entered.lock().unwrap().take().unwrap().send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        serde_json::to_vec(&session).unwrap()
    }));
    let backend = Mock::new(vec![
        delayed,
        caller_step(
            path,
            &token,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    state.read_cache.put_account_json(
        id,
        "matches:None:50".into(),
        json!({"private":true}),
        Duration::from_secs(60),
    );
    let app = router_with_state(state.clone());
    let mut earlier = Box::pin(poll(&app, &token, "/v1/session"));
    assert!(futures::poll!(&mut earlier).is_pending());
    ready.await.unwrap();
    // Machine B revokes. Machine A receives no local invalidation.
    release.send(()).unwrap();
    assert_eq!(earlier.await.status(), StatusCode::OK);
    assert!(state.read_cache.cached_account_id(&token).is_none());
    // Even an independent earlier cache fill cannot confer authority.
    state
        .read_cache
        .record_actor(&token, &RequestActor::for_test(Some(id), u64::MAX));
    assert_eq!(
        poll(&app, &token, "/v1/matches").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(backend.finish().len(), 2);
}

#[tokio::test]
async fn invalidation_fences_in_flight_session_and_does_not_overwrite_new_check() {
    let (token, session) = active_identity();
    let path = "/rest/v1/rpc/read_current_session";
    let (entered, ready) = tokio::sync::oneshot::channel();
    let entered = Mutex::new(Some(entered));
    let (release, wait) = std::sync::mpsc::channel();
    let mut step = caller_step(path, &token, session.clone());
    step.reply = Some(Box::new(move |_| {
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        serde_json::to_vec(&session).unwrap()
    }));
    let backend = Mock::new_with_observer(
        vec![
            step,
            caller_step(
                path,
                &token,
                json!({"status":"fail","data":{"session":"unauthorized"}}),
            ),
        ],
        move |_| {
            if let Some(tx) = entered.lock().unwrap().take() {
                let _ = tx.send(());
            }
        },
    );
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    let app = router_with_state(state.clone());
    let mut older = Box::pin(poll(&app, &token, "/v1/session"));
    assert!(futures::poll!(&mut older).is_pending());
    ready.await.unwrap();
    state.read_cache.invalidate_token(&token);
    let mut newer = Box::pin(poll(&app, &token, "/v1/session"));
    assert!(futures::poll!(&mut newer).is_pending());
    release.send(()).unwrap();
    assert_eq!(older.await.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(newer.await.status(), StatusCode::UNAUTHORIZED);
    assert!(state.read_cache.cached_account_id(&token).is_none());
    assert_eq!(backend.finish().len(), 2);
}

#[tokio::test]
async fn supply_shop_caches_across_active_callers_rejects_unauthorized_and_invalidates_on_buy() {
    let (token_a, session_a) = active_identity();
    let (token_b, session_b) = active_identity();
    let (token_unauth, _) = identity();
    let pool_id = Uuid::new_v4();
    let product_id = Uuid::new_v4();
    let request_id = Uuid::new_v4();

    let shop_v1 =
        json!({"status":"success","data":{"pools":[{"poolId":pool_id,"remainingPackUnits":100}]}});
    let shop_v2 =
        json!({"status":"success","data":{"pools":[{"poolId":pool_id,"remainingPackUnits":99}]}});

    let version = "/rest/v1/rpc/read_my_shop_version";
    let fill = "/rest/v1/rpc/read_my_supply_shop";
    let initial = lobby_reply(&session_b, true, Value::Null);
    let mut reserved = initial.clone();
    reserved["data"]["version"] = json!("b".repeat(64));
    let mut held = shop_v1.clone();
    held["data"]["pools"][0]["reservedPackUnits"] = json!(7);
    let backend = Mock::new(vec![
        caller_step(
            version,
            &token_a,
            lobby_reply(&session_a, true, Value::Null),
        ),
        caller_step(fill, &token_a, shop_v1.clone()),
        caller_step(version, &token_b, initial),
        // A remote reservation changes the generation without a local eviction.
        caller_step(version, &token_b, reserved.clone()),
        caller_step(fill, &token_b, held),
        caller_step(
            version,
            &token_unauth,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        Step::json(
            "/rest/v1/rpc/buy_sealed_product",
            json!({"status":"success","data":{"receiptId":Uuid::new_v4()}}),
        ),
        // The local buy must also evict the entry independently of the version.
        caller_step(version, &token_b, reserved),
        caller_step(fill, &token_b, shop_v2.clone()),
    ]);

    let app = router(config(&backend.base).with_read_cache(true));

    // 1. Miss
    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/supply/shop")
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::OK);
    assert_eq!(
        body(r1).await["data"]["pools"][0]["remainingPackUnits"],
        100
    );

    // 2. Hit for Caller B (verifies session once)
    let r2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/supply/shop")
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2.status(), StatusCode::OK);
    assert_eq!(
        body(r2).await["data"]["pools"][0]["remainingPackUnits"],
        100
    );

    // 2b. Even an immediate repeat validates the live session again.
    let r2b = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/supply/shop")
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2b.status(), StatusCode::OK);
    assert_eq!(body(r2b).await["data"]["pools"][0]["reservedPackUnits"], 7);

    // 3. Unauthorized caller never sees cached data
    let r3 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/supply/shop")
                .header(header::AUTHORIZATION, format!("Bearer {token_unauth}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r3.status(), StatusCode::UNAUTHORIZED);

    // 4. Buy invalidates cache
    let buy = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/supply/shop/buy")
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "requestId": request_id,
                        "poolId": pool_id,
                        "sealedProductId": product_id,
                        "quantity": 1,
                        "maxTotalCoins": "500"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(buy.status(), StatusCode::OK);

    // 5. Post-invalidation read hits DB and observes updated supply
    let r5 = app
        .oneshot(
            Request::builder()
                .uri("/v1/supply/shop")
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r5.status(), StatusCode::OK);
    assert_eq!(body(r5).await["data"]["pools"][0]["remainingPackUnits"], 99);

    assert_eq!(backend.finish().len(), 10);
}

#[tokio::test]
async fn per_card_metadata_and_catalogue_cache_reuses_overlapping_batches_and_skips_custom() {
    let (token, session) = catalogue_identity();
    let id1 = Uuid::from_u128(10);
    let id2 = Uuid::from_u128(20);
    let id3 = Uuid::from_u128(30);
    let custom_id = Uuid::from_u128(40);

    let meta_12 = json!({"status":"success","data":{"printings":[],"definitions":[{"definitionId":id1,"name":"Lightning Bolt","oracleRef":"oracle:one","externalPrintingRef":"printing:one"},{"definitionId":id2,"name":"Mountain","oracleRef":"oracle:one","externalPrintingRef":"printing:one"}]}});
    let meta_3 = json!({"status":"success","data":{"printings":[],"definitions":[{"definitionId":id3,"name":"Forest","oracleRef":"oracle:one","externalPrintingRef":"printing:one"}]}});

    let cat_12 = json!({
        "status":"success",
        "data":{
            "cards":[
                {"id":id1,"name":"Lightning Bolt","oracleRef":"4457ed35-7c10-48c8-9776-456485fdf070"},
                {"id":id2,"name":"Mountain","oracleRef":"a3fb7228-e76b-4e96-a40e-20b5fed75685"}
            ],
            "printings":[]
        }
    });
    let cat_3 = json!({
        "status":"success",
        "data":{
            "cards":[
                {"id":id3,"name":"Forest","oracleRef":"b3fb7228-e76b-4e96-a40e-20b5fed75686"}
            ],
            "printings":[]
        }
    });
    let custom_catalogue = json!({
        "status":"success",
        "data":{
            "cards":[
                {"id":custom_id,"name":"Secret Custom","oracleRef":"custom:draft-1"}
            ],
            "printings":[]
        }
    });

    let backend = Mock::new(vec![
        // 1. card_metadata miss for [id2, id1]
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step(
            "/rest/v1/rpc/read_card_metadata",
            &token,
            catalogue_fill(meta_12, &json!(["standard"])),
        ),
        // 2. card_metadata overlapping [id3, id1] -> ONLY fetches missing [id3]!
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step(
            "/rest/v1/rpc/read_card_metadata",
            &token,
            catalogue_fill(meta_3, &json!(["standard"])),
        ),
        // 3. card_metadata full hit for [id1, id2, id3] -> checks live authority
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        // 4. catalogue/resolve miss for [id2, id1]
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step("/rest/v1/rpc/read_my_catalogue", &token, cat_12),
        // 5. catalogue/resolve overlapping [id3, id1] -> ONLY fetches missing [id3]!
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step("/rest/v1/rpc/read_my_catalogue", &token, cat_3),
        // Catalogue resolution has its own caller verification.
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        // 7. catalogue/resolve custom card -> NOT cached, hits DB twice
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step(
            "/rest/v1/rpc/read_my_catalogue",
            &token,
            custom_catalogue.clone(),
        ),
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step("/rest/v1/rpc/read_my_catalogue", &token, custom_catalogue),
    ]);

    let app = router(config(&backend.base).with_read_cache(true));

    // 1. Seed id1, id2
    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/catalogue/metadata")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"printingIds":[],"definitionIds":[id2, id1]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::OK);

    // 2. Overlapping [id3, id1] fetches ONLY id3 and returns sorted [id1, id3]
    let r2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/catalogue/metadata")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"printingIds":[],"definitionIds":[id3, id1]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2.status(), StatusCode::OK);
    let r2_body = body(r2).await;
    assert_eq!(
        r2_body["data"]["definitions"][0]["definitionId"],
        json!(id1)
    );
    assert_eq!(
        r2_body["data"]["definitions"][1]["definitionId"],
        json!(id3)
    );

    // 3. Full hit [id1, id2, id3] -> 0 read_card_metadata RPCs
    let r3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/catalogue/metadata")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"printingIds":[],"definitionIds":[id3, id1, id2]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r3.status(), StatusCode::OK);
    assert_eq!(
        body(r3).await["data"]["definitions"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    // 4 & 5 & 6: catalogue/resolve per-card partial & full hits
    for (defs, expected_len) in [
        (vec![id2, id1], 2),
        (vec![id3, id1], 2),
        (vec![id3, id2, id1], 3),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/catalogue/resolve")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"definitionIds":defs,"printingIds":[]}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            body(resp).await["data"]["cards"].as_array().unwrap().len(),
            expected_len
        );
    }

    // 7: custom card never enters global cache
    for _ in 0..2 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/catalogue/resolve")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"definitionIds":[custom_id],"printingIds":[]}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let calls = backend.finish();
    assert_eq!(calls.len(), 14);
    let meta_partial_req: Value = serde_json::from_slice(&calls[3].2).unwrap();
    assert_eq!(meta_partial_req["p_definition_ids"], json!([id3]));
    let cat_partial_req: Value = serde_json::from_slice(&calls[8].2).unwrap();
    assert_eq!(cat_partial_req["p_definitions"], json!([id3]));
}

#[tokio::test]
async fn shared_static_reads_cache_across_callers_preserve_account_id_and_reject_unauth() {
    let (token_a, session_a) = active_identity();
    let (token_b, session_b) = active_identity();
    let (token_unauth, _) = identity();
    let account_a = session_a["data"]["accountId"].as_str().unwrap().to_owned();
    let account_b = session_b["data"]["accountId"].as_str().unwrap().to_owned();
    let season_id = Uuid::new_v4();

    let seasons_a = json!({
        "status": "success",
        "data": {
            "accountId": account_a,
            "items": [{
                "id": season_id,
                "year": "2026",
                "quarter": "4",
                "startAt": "2026-10-01T00:00:00Z",
                "endAt": "2027-01-01T00:00:00Z",
                "state": "active"
            }],
            "nextCursor": null
        }
    });

    let backend = Mock::new(vec![
        // 1. Caller A miss -> resolves session + reads seasons
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step("/rest/v1/rpc/read_my_seasons", &token_a, seasons_a),
        // 2. Caller B hit -> verifies session once (then cached) and rewrites accountId to account_b
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_b,
            session_b.clone(),
        ),
        // 3. Unauthorized caller -> verifies session and fails 401
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_unauth,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);

    let app = router(config(&backend.base).with_read_cache(true));

    // 1. Caller A seeds cache
    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/seasons")
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::OK);
    assert_eq!(body(r1).await["data"]["accountId"], json!(account_a));

    // 2. Caller B hits cache and gets account_b (never account_a)
    let r2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/seasons")
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2.status(), StatusCode::OK);
    assert_eq!(body(r2).await["data"]["accountId"], json!(account_b));

    // 2b. Second hit for Caller B uses memoized token (0 DB calls!)
    let r2b = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/seasons")
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2b.status(), StatusCode::OK);
    assert_eq!(body(r2b).await["data"]["accountId"], json!(account_b));

    // 3. Unauthorized caller never sees cached seasons
    let r3 = app
        .oneshot(
            Request::builder()
                .uri("/v1/seasons")
                .header(header::AUTHORIZATION, format!("Bearer {token_unauth}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r3.status(), StatusCode::UNAUTHORIZED);

    assert_eq!(backend.finish().len(), 4);
}

#[tokio::test]
async fn presence_checks_each_observation_and_offline_cancels_pending_writes() {
    let (token, session) = active_identity();
    let account_id = session["data"]["accountId"].as_str().unwrap().to_owned();
    let path = "/rest/v1/rpc/check_my_presence";
    let mut steps = Vec::new();
    for _ in 0..5 {
        steps.push(caller_step(path,&token,json!({"status":"success","data":{"session":session["data"],"observed_at":chrono::Utc::now()}})));
    }
    steps.push(caller_step(
        path,
        &token,
        json!({"status":"fail","data":{"session":"unauthorized"}}),
    ));
    let backend = Mock::new(steps);
    let config = config(&backend.base).with_read_cache(true);
    let batch = config.presence_batch().unwrap();
    let app = router(config.with_presence_batch(batch.clone()));
    for status in ["online", "online", "away", "offline", "offline"] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/social/presence")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "status": status }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let parsed = body(resp).await;
        assert_eq!(parsed["data"]["accountId"], json!(account_id));
        assert_eq!(parsed["data"]["status"], json!(status));
    }

    for credential in [&token[..], "invalid"] {
        let request = Request::builder()
            .method("POST")
            .uri("/v1/social/presence")
            .header(header::AUTHORIZATION, format!("Bearer {credential}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"status":"online"}"#))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    tx.send(()).unwrap();
    batch.run(rx).await;
    let calls = backend.finish();
    assert_eq!(calls.len(), 6);
    for (i, call) in calls.iter().enumerate() {
        assert_eq!(
            serde_json::from_slice::<Value>(&call.2).unwrap(),
            json!({"p_offline":(3..5).contains(&i)})
        );
    }
}

#[tokio::test]
async fn session_checks_do_not_prime_history_or_other_routes() {
    let (token, session) = active_identity();
    let account_id = session["data"]["accountId"].as_str().unwrap().to_owned();

    let empty_quests = json!({
        "status": "success",
        "data": {
            "accountId": account_id,
            "utcDay": "2026-12-22",
            "daily": null,
            "items": [],
            "nextCursor": null
        }
    });
    let empty_matches = json!({
        "status": "success",
        "data": {
            "accountId": account_id,
            "items": [],
            "nextCursor": null
        }
    });

    let backend = Mock::new(vec![
        // Session snapshots are private to the flight.
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step(
            "/rest/v1/rpc/read_my_page_projection",
            &token,
            json!({"status":"success","data":{"session":session["data"],"version":"a".repeat(64)}}),
        ),
        caller_step(
            "/rest/v1/rpc/read_my_page_projection",
            &token,
            json!({"status":"success","data":{"session":session["data"],"version":"a".repeat(64),"projection":empty_quests["data"]}}),
        ),
        // 2. History must resolve independently of a delayed session response.
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        caller_step("/rest/v1/rpc/read_my_matches", &token, empty_matches),
        // 3. Explicit GET /v1/session always reads fresh from DB and invalidates on 401
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
        // 4. Subsequent /v1/quests after invalidation must re-check DB and reject 401
        caller_step(
            "/rest/v1/rpc/read_my_page_projection",
            &token,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);

    let app = router(config(&backend.base).with_read_cache(true));

    assert_eq!(
        poll(&app, &token, "/v1/session").await.status(),
        StatusCode::OK
    );
    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/quests")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::OK);

    let r2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/matches")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2.status(), StatusCode::OK);

    let r3 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/session")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r3.status(), StatusCode::UNAUTHORIZED);

    let r4 = app
        .oneshot(
            Request::builder()
                .uri("/v1/quests")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r4.status(), StatusCode::UNAUTHORIZED);

    assert_eq!(backend.finish().len(), 7);
}

#[tokio::test]
async fn partial_receipt_binds_session_and_exact_terms_without_a_second_purchase() {
    let (token, session) = active_identity();
    let listing = Uuid::new_v4();
    let request = Uuid::new_v4();
    let backend = Mock::new(vec![
        caller_step("/rest/v1/rpc/read_current_session", &token, session.clone()),
        Step::json(
            "/rest/v1/rpc/read_partial_purchase_receipt",
            json!({"status":"success","data":{"state":"unknown","response":null}}),
        ),
    ]);
    let response = router(config(&backend.base))
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/v1/market/listings/{listing}/buy-partial/disposition"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"requestId":request,"quantity":"1","expectedRevision":"4"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let calls = backend.finish();
    assert_eq!(
        serde_json::from_slice::<Value>(&calls[1].2).unwrap(),
        json!({
            "p_subject":session["data"]["subjectId"],"p_session":session["data"]["sessionId"],
            "p_request":request,"p_listing":listing,"p_quantity":"1","p_revision":"4"
        })
    );
}

#[tokio::test]
async fn invitation_routes_preserve_caller_and_wrap_raw_json() {
    let (token, _) = active_identity();
    let event = Uuid::new_v4();
    for (name, input, value) in [
        (
            "read_event_invitation",
            json!({"kind":"preview","eventId":event,"inviteCode":null}),
            json!({"state":"private"}),
        ),
        (
            "invite_event_friend",
            json!({"kind":"send","eventId":event,"recipientId":Uuid::new_v4()}),
            json!(true),
        ),
    ] {
        let backend = Mock::new(vec![caller_step(
            &format!("/rest/v1/rpc/{name}"),
            &token,
            value.clone(),
        )]);
        let response = router(config(&backend.base))
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/social/event-invitations")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(input.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"status":"success","data":value})
        );
        assert_eq!(backend.finish().len(), 1);
    }
}

#[tokio::test]
async fn catalogue_search_and_printings_cache_across_callers_and_reject_unauth() {
    let (token_a, session_a) = catalogue_identity();
    let (token_b, session_b) = catalogue_identity();
    let (token_unauth, _) = identity();
    let def_id = Uuid::new_v4();
    let printing_id = Uuid::new_v4();
    let set_id = Uuid::new_v4();
    let custom_def_id = Uuid::new_v4();
    let custom_printing_id = Uuid::new_v4();

    let rich_page = json!({
        "status": "success",
        "data": {
            "items": [{ "printingId": printing_id, "name": "Sol Ring", "oracleRef": "scryfall:oracle-sol-ring", "externalPrintingRef": "scryfall:sol-ring-1" }],
            "nextCursor": null
        }
    });
    let standard_printings = json!({
        "status": "success",
        "data": {
            "items": [{
                "id": printing_id,
                "definitionId": def_id,
                "externalPrintingRef": "scryfall:sol-ring-1",
                "rarity": "uncommon",
                "finish": "nonfoil",
                "collectorNumber": "1",
                "language": "en",
                "set": { "id": set_id, "name": "Foundations", "code": "fdn" }
            }],
            "nextCursor": null
        }
    });
    let custom_printings = json!({
        "status": "success",
        "data": {
            "items": [{
                "id": custom_printing_id,
                "definitionId": custom_def_id,
                "externalPrintingRef": "custom:printing-1",
                "rarity": "rare",
                "finish": "nonfoil",
                "collectorNumber": "001",
                "language": "en",
                "set": { "id": set_id, "name": "Custom", "code": "cst" }
            }],
            "nextCursor": null
        }
    });
    let sets_page = json!({
        "status": "success",
        "data": {
            "items": [{
                "id": set_id,
                "name": "Foundations",
                "code": "fdn"
            }],
            "nextCursor": null
        }
    });
    let cards_page = json!({
        "status": "success",
        "data": {
            "items": [{
                "id": def_id,
                "name": "Sol Ring",
                "oracleRef": "scryfall:oracle-sol-ring"
            }],
            "nextCursor": null
        }
    });

    let backend = Mock::new(vec![
        // 1. Caller A misses search_cards_rich -> populates shared cache
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step(
            "/rest/v1/rpc/search_cards_rich",
            &token_a,
            catalogue_fill(rich_page, &json!(["standard"])),
        ),
        // 2. Caller B hits search_cards_rich -> verifies session once, 0 search RPCs
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_b,
            session_b.clone(),
        ),
        // 3. Unauthorized caller -> verifies session, rejected 401
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_unauth,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
        // 4. Caller A misses /v1/cards/:id/printings -> populates shared cache
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step(
            "/rest/v1/rpc/read_my_printings",
            &token_a,
            standard_printings,
        ),
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_b,
            session_b.clone(),
        ),
        // 5 & 6. Custom printing is never cached globally (hits backend twice)
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step(
            "/rest/v1/rpc/read_my_printings",
            &token_a,
            custom_printings.clone(),
        ),
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step("/rest/v1/rpc/read_my_printings", &token_a, custom_printings),
        // 7. Caller A session check when Caller A hits cached /v1/cards/:id/printings
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        // Validate the bearer on each hit, even after a prior active session.
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step("/rest/v1/rpc/read_my_sets", &token_a, sets_page),
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_b,
            session_b.clone(),
        ),
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        caller_step("/rest/v1/rpc/read_my_cards", &token_a, cards_page),
        caller_step("/rest/v1/rpc/read_current_session", &token_b, session_b),
    ]);

    let app = router(config(&backend.base).with_read_cache(true));

    // 1. Caller A seeds search_cards_rich cache
    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/catalogue/cards?query=Sol%20Ring&limit=60&uniqueCards=true")
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::OK);
    assert_eq!(
        body(r1).await["data"]["items"][0]["name"],
        json!("Sol Ring")
    );

    // 2. Caller B with different casing hits the same normalized cache key (0 search RPCs)
    let r2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/catalogue/cards?query=sol%20ring&limit=60&uniqueCards=true")
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2.status(), StatusCode::OK);
    assert_eq!(
        body(r2).await["data"]["items"][0]["name"],
        json!("Sol Ring")
    );

    // 3. Unauthorized caller never sees cached search results
    let r3 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/catalogue/cards?query=sol%20ring&limit=60&uniqueCards=true")
                .header(header::AUTHORIZATION, format!("Bearer {token_unauth}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r3.status(), StatusCode::UNAUTHORIZED);

    // 4. Caller A seeds /v1/cards/:id/printings; Caller B revalidates before reuse
    let p1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/cards/{def_id}/printings"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p1.status(), StatusCode::OK);

    let p2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/cards/{def_id}/printings"))
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p2.status(), StatusCode::OK);
    assert_eq!(body(p2).await["data"]["items"][0]["id"], json!(printing_id));

    // 5 & 6. Custom printings never enter global cache
    for _ in 0..2 {
        let pc = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/cards/{custom_def_id}/printings"))
                    .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pc.status(), StatusCode::OK);
    }

    // 7. Caller A hitting cached /v1/cards/:id/printings verifies token_a once
    let p3 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/cards/{def_id}/printings"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(p3.status(), StatusCode::OK);

    // 8. Caller A seeds /v1/sets; Caller B revalidates and hits shared cache
    for token in [&token_a, &token_b] {
        let s = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/sets")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(s.status(), StatusCode::OK);
        assert_eq!(body(s).await["data"]["items"][0]["code"], json!("fdn"));
    }

    // 9. Caller A seeds /v1/cards; Caller B hits normalized shared cache
    for (token, query) in [(&token_a, "Sol%20Ring"), (&token_b, "sol%20ring")] {
        let c = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/cards?query={query}"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(c.status(), StatusCode::OK);
        assert_eq!(body(c).await["data"]["items"][0]["name"], json!("Sol Ring"));
    }

    assert_eq!(backend.finish().len(), 18);
}

#[tokio::test]
async fn catalogue_and_owner_bursts_share_fills_but_never_session_authority() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    let (a, session_a) = catalogue_identity();
    let (b, session_b) = catalogue_identity();
    let fills = Arc::new([const { AtomicUsize::new(0) }; 4]);
    let checks = Arc::new(AtomicUsize::new(0));
    let revoked = Arc::new(AtomicBool::new(false));
    let version = Arc::new(AtomicUsize::new(1));
    let handler = {
        let checks = checks.clone();
        let identities = Arc::new(HashMap::from([
            (a.clone(), session_a.clone()),
            (b.clone(), session_b.clone()),
        ]));
        let fills = fills.clone();
        let revoked = revoked.clone();
        let version = version.clone();
        let defaults = json!({"backId":Uuid::new_v4(),"sleeveId":Uuid::new_v4(),"diceId":Uuid::new_v4(),"playmatId":null});
        move |Path(rpc): Path<String>, headers: HeaderMap, Json(args): Json<Value>| {
            let checks = checks.clone();
            let sessions = identities.clone();
            let fills = fills.clone();
            let revoked = revoked.clone();
            let version = version.clone();
            let defaults = defaults.clone();
            async move {
                if rpc == "create_deck_command" {
                    version.fetch_add(1, SeqCst);
                    return Json(json!({"status":"success","data":{"resourceId":Uuid::new_v4()}}));
                }
                let token = bearer(&headers).unwrap();
                let unauthorized = json!({"status":"fail","data":{"session":"unauthorized"}});
                let Some(session) = sessions.get(&token) else {
                    return Json(unauthorized);
                };
                if revoked.load(SeqCst) {
                    return Json(unauthorized);
                }
                let id = &session["data"]["accountId"];
                let v = version.load(SeqCst);
                let mut data = json!({"session":session["data"], "version":format!("{v:064x}")});
                let library = args["p_library"] == true;
                match rpc.as_str() {
                    "read_current_session" => return Json(session.clone()),
                    "read_my_projection_version" => {
                        checks.fetch_add(1, SeqCst);
                    }
                    "read_my_versioned_projection" => {
                        fills[usize::from(library)].fetch_add(1, SeqCst);
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        data["projection"] = if library {
                            json!({"items":[{"id":id,"name":format!("Deck {v}"),"mode":"collection","currentRevisionId":null,
                                "format":{"id":Uuid::new_v4(),"key":"standard","name":"Standard"},"appearance":defaults}],
                                "nextCursor":null})
                        } else {
                            json!({"accountId":id,"username":"owner","state":"active","appearanceRevision":v.to_string(),
                                "defaults":defaults,"wallet":{"owned":"1","held":"0","available":"1"}})
                        };
                    }
                    "read_my_cards" | "search_cards_rich" => {
                        fills[2 + usize::from(rpc == "search_cards_rich")].fetch_add(1, SeqCst);
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        data = json!({"items":[],"nextCursor":null});
                        if rpc == "search_cards_rich" {
                            data["publicFormats"] = session["data"]["publicFormats"].clone();
                        }
                    }
                    "set_my_profile_badge" => {
                        version.fetch_add(1, SeqCst);
                        data = json!({"accountId":id});
                    }
                    _ => panic!("unexpected RPC {rpc}"),
                }
                Json(json!({"status":"success","data":data}))
            }
        }
    };
    let backend = Router::new().route("/rest/v1/rpc/{rpc}", post(handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
    let app = router(config(&format!("http://{addr}")).with_read_cache(true));
    let paths = [
        "/v1/account",
        "/v1/decks",
        "/v1/cards?query=Ring",
        "/v1/catalogue/cards?query=Ring",
    ];
    for (index, path) in paths.iter().enumerate() {
        let requests = (0..16).map(|i| poll(&app, if i % 2 == 0 { &a } else { &b }, path));
        for (i, response) in futures::future::join_all(requests)
            .await
            .into_iter()
            .enumerate()
        {
            assert_eq!(response.status(), StatusCode::OK);
            let value = body(response).await;
            let expected = if i % 2 == 0 { &session_a } else { &session_b };
            match index {
                0 => assert_eq!(value["data"]["accountId"], expected["data"]["accountId"]),
                1 => assert_eq!(
                    value["data"]["items"][0]["id"],
                    expected["data"]["accountId"]
                ),
                _ => assert_eq!(value["data"]["items"], json!([])),
            }
            assert!(value["data"].get("session").is_none());
        }
        assert_eq!(fills[index].load(SeqCst), if index < 2 { 2 } else { 1 });
    }
    assert_eq!(
        checks.load(SeqCst),
        4,
        "one pre-dispatch check per bearer and projection"
    );
    for path in [
        "/v1/decks?limit=50",
        "/v1/cards?limit=50&query=%20ring%20&exact=false",
        "/v1/catalogue/cards?uniqueCards=false&query=RING",
    ] {
        assert_eq!(poll(&app, &b, path).await.status(), StatusCode::OK);
    }
    assert_eq!(fills.each_ref().map(|n| n.load(SeqCst)), [2, 2, 1, 1]);
    for path in [
        "/v1/decks?limit=10",
        "/v1/cards?query=Ring&exact=true",
        "/v1/catalogue/cards?query=Ring&uniqueCards=true",
    ] {
        assert_eq!(poll(&app, &a, path).await.status(), StatusCode::OK);
    }
    assert_eq!(fills.each_ref().map(|n| n.load(SeqCst)), [2, 3, 2, 2]);
    mutate(
        &app,
        &a,
        "/v1/account/profile/badge",
        json!({"badge":"rank"}),
    )
    .await;
    assert_eq!(
        body(poll(&app, &a, paths[0]).await).await["data"]["appearanceRevision"],
        "2"
    );
    assert_eq!(
        body(poll(&app, &a, paths[1]).await).await["data"]["items"][0]["name"],
        "Deck 2"
    );
    // External writes have the same effect without a local HTTP notification.
    version.fetch_add(1, SeqCst);
    assert_eq!(
        body(poll(&app, &a, paths[1]).await).await["data"]["items"][0]["name"],
        "Deck 3"
    );
    let create = json!({"name":"Owned","mode":"collection","formatId":Uuid::new_v4(),"requestId":Uuid::new_v4()});
    let created = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/decks")
                .header(header::AUTHORIZATION, format!("Bearer {a}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(create.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::ACCEPTED);
    assert_eq!(
        body(poll(&app, &a, paths[1]).await).await["data"]["items"][0]["name"],
        "Deck 4"
    );
    revoked.store(true, SeqCst);
    for path in paths {
        for token in [a.as_str(), "malformed"] {
            assert_eq!(
                poll(&app, token, path).await.status(),
                StatusCode::UNAUTHORIZED
            );
        }
    }
    server.abort();
}

#[tokio::test]
async fn owner_fill_racing_a_write_cannot_poison_the_previous_version() {
    let (token, session) = active_identity();
    let proof = "/rest/v1/rpc/read_my_projection_version";
    let fill = "/rest/v1/rpc/read_my_versioned_projection";
    let version = |v: &str| json!({"status":"success","data":{"session":session["data"],"version":v.repeat(64)}});
    let mut racing = version("b");
    racing["data"]["projection"] = json!({"items":[],"nextCursor":null});
    let mut denied = version("a");
    denied["data"]["session"]["sessionId"] = json!(Uuid::new_v4());
    let backend = Mock::new(vec![
        caller_step(proof, &token, version("a")),
        caller_step(fill, &token, racing),
        // A create/delete pair can restore the original version. Fetch again.
        caller_step(proof, &token, version("a")),
        caller_step(
            fill,
            &token,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
        caller_step(proof, &token, denied),
    ]);
    let app = router(config(&backend.base).with_read_cache(true));
    for status in [
        StatusCode::OK,
        StatusCode::UNAUTHORIZED,
        StatusCode::SERVICE_UNAVAILABLE,
    ] {
        assert_eq!(poll(&app, &token, "/v1/decks").await.status(), status);
    }
    assert_eq!(backend.finish().len(), 5);
}

#[tokio::test]
async fn pending_deletion_bypasses_even_a_warm_owner_page() {
    let (token, session) = active_identity();
    let version = "c".repeat(64);
    let proof = "/rest/v1/rpc/read_my_projection_version";
    let mut context = json!({"session": session["data"], "version":version});
    let active = caller_step(proof, &token, json!({"status":"success","data":context}));
    context["projection"] = json!({"items":[],"nextCursor":null});
    let fill = caller_step(
        "/rest/v1/rpc/read_my_versioned_projection",
        &token,
        json!({"status":"success","data":context}),
    );
    let mut pending = session["data"].clone();
    pending["state"] = json!("deletion_pending");
    let backend = Mock::new(vec![
        active,
        fill,
        caller_step(
            proof,
            &token,
            json!({"status":"success","data":{"session":pending,"version":version}}),
        ),
        caller_step(
            "/rest/v1/rpc/read_my_deck_library",
            &token,
            json!({"status":"fail","data":{"account":"unavailable"}}),
        ),
    ]);
    let app = router(config(&backend.base).with_read_cache(true));
    assert_eq!(
        poll(&app, &token, "/v1/decks").await.status(),
        StatusCode::OK
    );
    assert_eq!(
        poll(&app, &token, "/v1/decks").await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(backend.finish().len(), 4);
}

#[tokio::test]
async fn catalogue_hit_after_remote_revocation_cannot_join_a_dispatched_check() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let (token, session) = active_identity();
    let checks = Arc::new(AtomicUsize::new(0));
    let snapshot = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let handler = {
        let checks = checks.clone();
        let snapshot = snapshot.clone();
        let release = release.clone();
        move |Path(rpc): Path<String>| {
            let checks = checks.clone();
            let snapshot = snapshot.clone();
            let release = release.clone();
            let session = session.clone();
            async move {
                if rpc == "read_my_cards" {
                    return Json(json!({"status":"success","data":{"items":[],"nextCursor":null}}));
                }
                assert_eq!(rpc, "read_current_session");
                match checks.fetch_add(1, SeqCst) {
                    0 => Json(session),
                    1 => {
                        // Freeze a successful snapshot while a different VM revokes it.
                        snapshot.notify_one();
                        release.notified().await;
                        Json(session)
                    }
                    _ => Json(json!({"status":"fail","data":{"session":"unauthorized"}})),
                }
            }
        }
    };
    let backend = Router::new().route("/rest/v1/rpc/{rpc}", post(handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
    let app = router(config(&format!("http://{addr}")).with_read_cache(true));
    let uri = "/v1/cards";
    assert_eq!(poll(&app, &token, uri).await.status(), StatusCode::OK);
    let mut earlier = Box::pin(poll(&app, &token, uri));
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::select! {
            _ = snapshot.notified() => {}
            _ = &mut earlier => panic!("expected a delayed authority check"),
        }
        assert_eq!(
            poll(&app, &token, uri).await.status(),
            StatusCode::UNAUTHORIZED
        );
    })
    .await
    .unwrap();
    // The newer denial must displace the earlier positive snapshot even
    // before that worker returns. It must not become a retryable outage.
    assert_eq!(earlier.await.status(), StatusCode::UNAUTHORIZED);
    release.notify_one();
    assert_eq!(checks.load(SeqCst), 3);
    server.abort();
}

#[tokio::test]
async fn warm_catalogue_and_session_bursts_respect_remaining_lobby_and_auth_budgets() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let callers: Vec<_> = (0..32).map(|_| active_identity()).collect();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let handler = {
        let sessions = Arc::new(callers.iter().cloned().collect::<HashMap<_, _>>());
        let peak = peak.clone();
        let reads = reads.clone();
        move |Path(rpc): Path<String>, headers: HeaderMap| {
            let session = sessions[&bearer(&headers).unwrap()].clone();
            let peak = peak.clone();
            let in_flight = in_flight.clone();
            let reads = reads.clone();
            async move {
                if rpc == "read_my_cards" {
                    reads.fetch_add(1, SeqCst);
                    return Json(json!({"status":"success","data":{"items":[],"nextCursor":null}}));
                }
                assert_eq!(rpc, "read_current_session");
                peak.fetch_max(in_flight.fetch_add(1, SeqCst) + 1, SeqCst);
                tokio::time::sleep(Duration::from_millis(10)).await;
                in_flight.fetch_sub(1, SeqCst);
                Json(session)
            }
        }
    };
    let backend = Router::new().route("/rest/v1/rpc/{rpc}", post(handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
    let state = ApiState::new(config(&format!("http://{addr}")).with_read_cache(true));
    let app = router_with_state(state.clone());
    let uri = "/v1/cards";
    assert_eq!(
        poll(&app, &callers[0].0, uri).await.status(),
        StatusCode::OK
    );
    let mut busy = Vec::new();
    for _ in 0..22 {
        busy.push(
            state
                .read_cache
                .acquire_lobby_read_permit()
                .await
                .unwrap()
                .unwrap(),
        );
    }
    let requests = callers.iter().map(|(token, _)| poll(&app, token, uri));
    for response in futures::future::join_all(requests).await {
        assert_eq!(response.status(), StatusCode::OK);
    }
    assert!(peak.load(SeqCst) <= 2);
    assert_eq!(reads.load(SeqCst), 1);
    for bound in [2, session_flights::AUTH_WORKERS] {
        peak.store(0, SeqCst);
        let requests = callers
            .iter()
            .map(|(token, _)| poll(&app, token, "/v1/session"));
        for response in futures::future::join_all(requests).await {
            assert_eq!(response.status(), StatusCode::OK);
        }
        assert!((1..=bound).contains(&peak.load(SeqCst)));
        busy.clear();
    }
    server.abort();
}

#[tokio::test]
async fn pending_deletion_neither_populates_nor_consumes_catalogue_pages() {
    let (token, active) = active_identity();
    let mut pending = active.clone();
    pending["data"]["state"] = json!("deletion_pending");
    let page = json!({"status":"success","data":{"items":[],"nextCursor":null}});
    let check = "/rest/v1/rpc/read_current_session";
    let read = "/rest/v1/rpc/read_my_cards";
    let backend = Mock::new(vec![
        caller_step(check, &token, pending.clone()),
        caller_step(read, &token, page.clone()),
        caller_step(check, &token, active.clone()),
        caller_step(read, &token, page.clone()),
        caller_step(check, &token, pending),
        caller_step(read, &token, page),
        caller_step(check, &token, active),
    ]);
    let app = router(config(&backend.base).with_read_cache(true));
    for _ in 0..4 {
        assert_eq!(
            poll(&app, &token, "/v1/cards").await.status(),
            StatusCode::OK
        );
    }
    assert_eq!(backend.finish().len(), 7);
}

#[tokio::test]
async fn rich_catalogue_never_shares_custom_or_unreviewed_fields() {
    let (a, session_a) = catalogue_identity();
    let (b, session_b) = catalogue_identity();
    for private in [
        json!({"name":"Missing both"}),
        json!({"externalPrintingRef":"official","oracleRef":"official","legalities":{"pilot":"legal"}}),
        json!({"oracleRef":"official"}),
        json!({"externalPrintingRef":"official"}),
        json!({"externalPrintingRef":"official","oracleRef":null}),
        json!({"externalPrintingRef":"","oracleRef":"official"}),
        json!({"externalPrintingRef":"official","oracleRef":" custom:one"}),
        json!({"externalPrintingRef":"official","oracleRef":"custom:one"}),
        json!({"externalPrintingRef":"custom:two","oracleRef":"official"}),
        json!({"externalPrintingRef":"official","oracleRef":"official","accountId":Uuid::new_v4()}),
        json!({"externalPrintingRef":"official","oracleRef":"official","faces":[{"owner":Uuid::new_v4()}]}),
    ] {
        let rpc = "/rest/v1/rpc/search_cards_rich";
        let backend = Mock::new(vec![
            caller_step("/rest/v1/rpc/read_current_session", &a, session_a.clone()),
            caller_step(
                rpc,
                &a,
                json!({"status":"success","data":{"items":[private],"nextCursor":null,"publicFormats":["standard"]}}),
            ),
            caller_step("/rest/v1/rpc/read_current_session", &b, session_b.clone()),
            caller_step(
                rpc,
                &b,
                json!({"status":"success","data":{"items":[],"nextCursor":null}}),
            ),
        ]);
        let app = router(config(&backend.base).with_read_cache(true));
        let uri = "/v1/catalogue/cards";
        assert_eq!(
            body(poll(&app, &a, uri).await).await["data"]["items"][0],
            private
        );
        assert_eq!(
            body(poll(&app, &b, uri).await).await["data"]["items"],
            json!([])
        );
        assert_eq!(backend.finish().len(), 4);
    }
}

#[tokio::test]
async fn event_detail_caches_per_account_skips_lending_for_collection_and_invalidates_all_callers_on_write()
 {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (token_a, session_a) = active_identity();
    let (token_b, session_b) = active_identity();
    let (token_unauth, _) = identity();
    let account_a = session_a["data"]["accountId"].as_str().unwrap().to_owned();
    let account_b = session_b["data"]["accountId"].as_str().unwrap().to_owned();
    let event_collection = Uuid::new_v4();
    let event_open = Uuid::new_v4();
    let part_a = Uuid::new_v4();
    let part_b = Uuid::new_v4();
    let part_dropped = Uuid::new_v4();
    let deck_rev_a = Uuid::new_v4().to_string();
    let deck_rev_b = Uuid::new_v4().to_string();

    #[derive(Clone)]
    struct MockState {
        token_a: String,
        token_b: String,
        session_a: Value,
        session_b: Value,
        account_a: String,
        account_b: String,
        event_collection: Uuid,
        event_open: Uuid,
        part_a: Uuid,
        part_b: Uuid,
        part_dropped: Uuid,
        deck_rev_a: String,
        deck_rev_b: String,
        handles_hits: Arc<AtomicUsize>,
        event_hits: Arc<AtomicUsize>,
        participants_hits: Arc<AtomicUsize>,
        lent_hits: Arc<AtomicUsize>,
        ready_state: Arc<std::sync::atomic::AtomicBool>,
    }

    let mock_state = MockState {
        token_a: token_a.clone(),
        token_b: token_b.clone(),
        session_a,
        session_b,
        account_a: account_a.clone(),
        account_b: account_b.clone(),
        event_collection,
        event_open,
        part_a,
        part_b,
        part_dropped,
        deck_rev_a: deck_rev_a.clone(),
        deck_rev_b: deck_rev_b.clone(),
        handles_hits: Arc::new(AtomicUsize::new(0)),
        event_hits: Arc::new(AtomicUsize::new(0)),
        participants_hits: Arc::new(AtomicUsize::new(0)),
        lent_hits: Arc::new(AtomicUsize::new(0)),
        ready_state: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    };

    let bearer_from = |headers: &axum::http::HeaderMap| -> Option<String> {
        headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")
            .map(str::to_owned)
    };

    let mock_router = axum::Router::new()
        .route(
            "/rest/v1/rpc/read_current_session",
            axum::routing::post({
                move |State(st): State<MockState>, headers: axum::http::HeaderMap| async move {
                    match bearer_from(&headers).as_deref() {
                        Some(t) if t == st.token_a => Json(st.session_a.clone()),
                        Some(t) if t == st.token_b => Json(st.session_b.clone()),
                        _ => Json(json!({"status":"fail","data":{"session":"unauthorized"}})),
                    }
                }
            }),
        )
        .route(
            "/rest/v1/rpc/read_my_event_projection",
            axum::routing::post({
                move |State(st): State<MockState>,
                      headers: axum::http::HeaderMap,
                      Json(args): Json<Value>| async move {
                    let caller = bearer_from(&headers);
                    let is_a = caller.as_deref() == Some(st.token_a.as_str());
                    let is_b = caller.as_deref() == Some(st.token_b.as_str());
                    let session = if is_a {
                        &st.session_a
                    } else if is_b {
                        &st.session_b
                    } else {
                        return Json(json!({"status":"fail","data":{"session":"unauthorized"}}));
                    };
                    if args["p_fill"] != true {
                        return Json(lobby_reply(session, false, Value::Null));
                    }
                    st.handles_hits.fetch_add(1, Ordering::SeqCst);
                    let lent = if args["p_event_id"] == json!(st.event_open) {
                        st.lent_hits.fetch_add(1, Ordering::SeqCst);
                        json!([{"id":Uuid::new_v4(),"deck":{"name":"Loaner"}}])
                    } else {
                        json!([])
                    };
                    Json(lobby_reply(
                        session,
                        false,
                        json!({"lent":lent,"handles":{
                            "hostUsername":"Alice","allReady":st.ready_state.load(Ordering::SeqCst),
                            "participants":{
                                st.part_a.to_string():{"username":"Alice","is_self":is_a},
                                st.part_b.to_string():{"username":"Bob","is_self":is_b}
                            }
                        }}),
                    ))
                }
            }),
        )
        .route(
            "/rest/v1/event",
            axum::routing::get({
                move |State(st): State<MockState>, uri: axum::http::Uri| async move {
                    st.event_hits.fetch_add(1, Ordering::SeqCst);
                    let query = uri.query().unwrap_or("");
                    let is_open = query.contains(&st.event_open.to_string());
                    let id = if is_open {
                        st.event_open
                    } else {
                        st.event_collection
                    };
                    let play_mode = if is_open { "open" } else { "collection" };
                    Json(json!([{
                        "id": id,
                        "play_mode": play_mode,
                        "card_source": "constructed",
                        "state": "lobby",
                        "title": "Table Test",
                        "allow_ai_bots": true,
                        "prizes": [],
                        "messages": []
                    }]))
                }
            }),
        )
        .route(
            "/rest/v1/event_participant",
            axum::routing::get({
                move |State(st): State<MockState>| async move {
                    st.participants_hits.fetch_add(1, Ordering::SeqCst);
                    let ready_b = st.ready_state.load(Ordering::SeqCst);
                    Json(json!([
                        {
                            "id": st.part_a,
                            "seat_index": 0,
                            "account_id": st.account_a,
                            "deck_revision_id": st.deck_rev_a,
                            "is_ready": true,
                            "dropped": false
                        },
                        {
                            "id": st.part_b,
                            "seat_index": 1,
                            "account_id": st.account_b,
                            "deck_revision_id": st.deck_rev_b,
                            "is_ready": ready_b,
                            "dropped": false
                        },
                        {
                            "id": st.part_dropped,
                            "seat_index": 2,
                            "account_id": Uuid::new_v4(),
                            "deck_revision_id": null,
                            "is_ready": false,
                            "dropped": true
                        }
                    ]))
                }
            }),
        )
        .route(
            "/rest/v1/rpc/set_event_ready",
            axum::routing::post({
                move |State(st): State<MockState>, headers: axum::http::HeaderMap| async move {
                    if bearer_from(&headers).as_deref() != Some(st.token_b.as_str()) {
                        return Json(json!({"status":"fail","data":{"session":"unauthorized"}}));
                    }
                    st.ready_state.store(true, Ordering::SeqCst);
                    Json(json!({"status":"success","data":{"ready":true}}))
                }
            }),
        )
        .with_state(mock_state.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let app = router(config(&format!("http://{addr}")).with_read_cache(true));

    // 1. Caller A misses on Collection lobby: 1 wave, 0 lent-deck RPCs, dropped seat filtered, B's deck redacted
    let polls = (0..12).map(|_| {
        app.clone().oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
    });
    let mut responses = futures::future::join_all(polls).await.into_iter();
    let r_a1 = responses.next().unwrap().unwrap();
    for response in responses {
        let response = response.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let snapshot = body(response).await;
        assert_eq!(
            snapshot["data"]["participants"][0]["deck_revision_id"],
            json!(deck_rev_a)
        );
        assert_eq!(
            snapshot["data"]["participants"][1]["deck_revision_id"],
            Value::Null
        );
    }
    assert_eq!(r_a1.status(), StatusCode::OK);
    let b_a1 = body(r_a1).await;
    let parts_a1 = b_a1["data"]["participants"].as_array().unwrap();
    assert_eq!(parts_a1.len(), 2, "dropped lobby seat must be filtered out");
    assert_eq!(parts_a1[0]["deck_revision_id"], json!(deck_rev_a));
    assert_eq!(parts_a1[1]["deck_revision_id"], Value::Null);
    assert_eq!(parts_a1[1]["is_ready"], json!(false));
    assert_eq!(mock_state.handles_hits.load(Ordering::SeqCst), 1);
    assert_eq!(mock_state.event_hits.load(Ordering::SeqCst), 1);
    assert_eq!(mock_state.participants_hits.load(Ordering::SeqCst), 1);
    assert_eq!(mock_state.lent_hits.load(Ordering::SeqCst), 0);

    // 2. Caller A second poll validates the session and reuses the cached detail
    let r_a2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_a2.status(), StatusCode::OK);
    assert_eq!(mock_state.event_hits.load(Ordering::SeqCst), 1);

    // 3. Caller B gets its OWN per-account view (B's deck visible, A's redacted)
    let r_b1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_b1.status(), StatusCode::OK);
    let b_b1 = body(r_b1).await;
    let parts_b1 = b_b1["data"]["participants"].as_array().unwrap();
    assert_eq!(parts_b1[0]["deck_revision_id"], Value::Null);
    assert_eq!(parts_b1[1]["deck_revision_id"], json!(deck_rev_b));
    assert_eq!(mock_state.event_hits.load(Ordering::SeqCst), 2);

    // 4. Caller B second poll validates the session and reuses the cached detail
    let r_b2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_b2.status(), StatusCode::OK);
    assert_eq!(mock_state.event_hits.load(Ordering::SeqCst), 2);

    // 5. Unauthorized read fails 401; unauthorized write fails 401 and does NOT bust Caller A's cache
    let r_unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_unauth}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_unauth.status(), StatusCode::UNAUTHORIZED);

    let w_unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v1/events/{event_collection}/ready"))
                .header(header::AUTHORIZATION, format!("Bearer {token_unauth}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"ready": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(w_unauth.status(), StatusCode::UNAUTHORIZED);

    let r_a_still_cached = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_a_still_cached.status(), StatusCode::OK);
    assert_eq!(mock_state.event_hits.load(Ordering::SeqCst), 2);

    // 6. Caller B toggles ready -> invalidates Caller A's cached event view immediately
    let w_b = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v1/events/{event_collection}/ready"))
                .header(header::AUTHORIZATION, format!("Bearer {token_b}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"ready": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(w_b.status(), StatusCode::OK);

    let r_a3 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_collection}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_a3.status(), StatusCode::OK);
    let b_a3 = body(r_a3).await;
    assert_eq!(b_a3["data"]["participants"][1]["is_ready"], json!(true));
    assert_eq!(b_a3["data"]["event"]["allReady"], json!(true));
    assert_eq!(mock_state.event_hits.load(Ordering::SeqCst), 3);

    // 7. Open Play Constructed event DOES fetch read_event_lent_decks_for_event and caches it
    let r_open1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_open}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_open1.status(), StatusCode::OK);
    let b_open1 = body(r_open1).await;
    assert_eq!(
        b_open1["data"]["lentDecks"][0]["deck"]["name"],
        json!("Loaner")
    );
    assert_eq!(mock_state.lent_hits.load(Ordering::SeqCst), 1);

    let r_open2 = app
        .oneshot(
            Request::builder()
                .uri(format!("/v1/events/{event_open}"))
                .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_open2.status(), StatusCode::OK);
    assert_eq!(mock_state.lent_hits.load(Ordering::SeqCst), 1);

    server.abort();
}

async fn poll(app: &Router, token: &str, uri: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn mutate(app: &Router, token: &str, uri: &str, data: Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(data.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn formats_batch_only_before_dispatch_and_never_reuse_grants_or_session_authority() {
    let (a, session_a) = active_identity();
    let (b, session_b) = active_identity();
    let rpc = "/rest/v1/rpc/read_my_formats";
    let private = json!({"status":"success","data":{"items":[
        {"id":Uuid::new_v4(),"key":"pilot","name":"Pilot"}
    ],"nextCursor":null}});
    let empty = json!({"status":"success","data":{"items":[],"nextCursor":null}});
    let backend = Mock::new(vec![
        caller_step(rpc, &a, private.clone()),
        caller_step(rpc, &b, empty.clone()),
        caller_step(rpc, &a, empty.clone()),
        caller_step(
            rpc,
            &a,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    for (token, session) in [(&a, session_a), (&b, session_b)] {
        let account = serde_json::from_value(session["data"]["accountId"].clone()).unwrap();
        state
            .read_cache
            .record_actor(token, &RequestActor::for_test(Some(account), u64::MAX));
    }
    let app = router_with_state(state);
    let uri = "/v1/formats";
    for response in futures::future::join_all((0..12).map(|_| poll(&app, &a, uri))).await {
        assert_eq!(body(response).await, private);
    }
    assert_eq!(body(poll(&app, &b, uri).await).await, empty);
    assert_eq!(body(poll(&app, &a, uri).await).await, empty);
    assert_eq!(poll(&app, &a, uri).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(backend.finish().len(), 4);
}

#[tokio::test]
async fn summary_coalesces_public_reads_rebinds_viewer_and_invalidates_on_badge_change() {
    let (a, session_a) = active_identity();
    let (b, session_b) = active_identity();
    let (owner, session_owner) = active_identity();
    let (invalid, _) = identity();
    let player = session_owner["data"]["accountId"]
        .as_str()
        .unwrap()
        .to_owned();
    let uri = format!("/v1/players/{player}/summary");
    let summary = |viewer: &Value, badge: &str| {
        json!({"status":"success","data":{
            "viewerAccountId": viewer["data"]["accountId"], "person":{"id":player,"username":"Sam"},
            "selectedBadge":badge, "record":{"wins":2}
        }})
    };
    let rpc = "/rest/v1/rpc/read_player_public_summary";
    let session = "/rest/v1/rpc/read_player_summary_access";
    let access = |token: &str, viewer: &Value| {
        caller_step(session, token, lobby_reply(viewer, true, Value::Null))
    };
    let backend = Mock::new(vec![
        access(&a, &session_a),
        caller_step(rpc, &a, summary(&session_a, "old")),
        access(&b, &session_b),
        caller_step(
            session,
            &invalid,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
        access(&owner, &session_owner),
        caller_step(rpc, &owner, summary(&session_owner, "self")),
        caller_step(
            "/rest/v1/rpc/set_my_profile_badge",
            &owner,
            json!({"status":"success","data":{"accountId":player,"selectedBadge":"rank"}}),
        ),
        access(&b, &session_b),
        caller_step(rpc, &b, summary(&session_b, "rank")),
        access(&owner, &session_owner),
        caller_step(rpc, &owner, summary(&session_owner, "rank")),
        // A remote deletion sends no local invalidation. Both a warm hit
        // and a never-seen target must stop at the live access check.
        caller_step(
            session,
            &a,
            json!({"status":"fail","data":{"player":"unavailable"}}),
        ),
        caller_step(
            session,
            &a,
            json!({"status":"fail","data":{"player":"unavailable"}}),
        ),
    ]);
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    let app = router_with_state(state);
    let polls = (0..12).map(|_| poll(&app, &a, &uri));
    for response in futures::future::join_all(polls).await {
        assert_eq!(body(response).await, summary(&session_a, "old"));
    }
    assert_eq!(
        body(poll(&app, &b, &uri).await).await,
        summary(&session_b, "old")
    );
    assert_eq!(
        poll(&app, &invalid, &uri).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        poll(&app, &a, "/v1/players/bad/summary").await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        body(poll(&app, &owner, &uri).await).await,
        summary(&session_owner, "self")
    );
    mutate(
        &app,
        &owner,
        "/v1/account/profile/badge",
        json!({"badge":"rank"}),
    )
    .await;
    assert_eq!(
        body(poll(&app, &b, &uri).await).await,
        summary(&session_b, "rank")
    );
    assert_eq!(
        body(poll(&app, &owner, &uri).await).await,
        summary(&session_owner, "rank")
    );
    assert_eq!(poll(&app, &a, &uri).await.status(), StatusCode::NOT_FOUND);
    let missing = format!("/v1/players/{}/summary", Uuid::new_v4());
    assert_eq!(
        poll(&app, &a, &missing).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(backend.finish().len(), 13);
}

#[tokio::test]
async fn directory_coalesces_canonical_polls_isolates_viewers_and_refreshes_after_ready_and_expiry()
{
    let (a, session_a) = active_identity();
    let (b, session_b) = active_identity();
    let event = Uuid::new_v4();
    let private = json!({"status":"success","data":{"events":[{"id":event,"is_member":true,"visibility":"invite_only"}]}});
    let empty = json!({"status":"success","data":{"events":[]}});
    let rpc = "/rest/v1/rpc/read_my_directory_projection";
    let check = |token: &str, session: &Value, shared| {
        caller_step(rpc, token, lobby_reply(session, shared, Value::Null))
    };
    let fill = |token: &str, session: &Value, shared, body: &Value| {
        caller_step(
            rpc,
            token,
            lobby_reply(session, shared, body["data"].clone()),
        )
    };
    let backend = Mock::new(vec![
        check(&a, &session_a, false),
        fill(&a, &session_a, false, &private),
        check(&b, &session_b, true),
        fill(&b, &session_b, true, &empty),
        check(&a, &session_a, true),
        fill(&a, &session_a, true, &empty),
        check(&a, &session_a, false),
        caller_step(
            "/rest/v1/rpc/set_event_ready",
            &b,
            json!({"status":"success","data":{"ready":true}}),
        ),
        check(&a, &session_a, true),
        fill(&a, &session_a, true, &empty),
        check(&b, &session_b, true),
        check(&b, &session_b, false),
        fill(&b, &session_b, false, &private),
        check(&a, &session_a, false),
        fill(&a, &session_a, false, &private),
        caller_step(
            rpc,
            &a,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);
    let mut state = ApiState::new(config(&backend.base).with_read_cache(true));
    state.read_cache.isolate_event_changes();
    let app = router_with_state(state);
    let uri = "/v1/events?playMode=open";
    let canonical = "/v1/events?state=lobby&limit=50&playMode=open";
    let polls = (0..12).map(|i| poll(&app, &a, if i % 2 == 0 { uri } else { canonical }));
    for response in futures::future::join_all(polls).await {
        assert_eq!(body(response).await, private);
    }
    assert_eq!(body(poll(&app, &b, uri).await).await, empty);
    assert_eq!(
        body(poll(&app, &a, "/v1/events?playMode=collection").await).await,
        empty
    );
    assert_eq!(body(poll(&app, &a, canonical).await).await, private);
    assert_eq!(
        poll(&app, &a, "/v1/events?playMode=bad").await.status(),
        StatusCode::BAD_REQUEST
    );
    mutate(
        &app,
        &b,
        &format!("/v1/events/{event}/ready"),
        json!({"ready":true}),
    )
    .await;
    assert_eq!(body(poll(&app, &a, uri).await).await, empty);
    // The same public page is served without a second fill, then a new personal
    // scope for the same bearer must bypass it immediately.
    assert_eq!(body(poll(&app, &b, uri).await).await, empty);
    assert_eq!(body(poll(&app, &b, uri).await).await, private);
    tokio::time::sleep(Duration::from_millis(3050)).await;
    assert_eq!(body(poll(&app, &a, uri).await).await, private);
    assert_eq!(poll(&app, &a, uri).await.status(), StatusCode::UNAUTHORIZED);
    let calls = backend.finish();
    assert_eq!(calls.len(), 16);
    assert_eq!(
        serde_json::from_slice::<Value>(&calls[1].2).unwrap(),
        json!({"p_play_mode":"open","p_state":"lobby","p_limit":50,"p_fill":true})
    );
}

#[tokio::test]
async fn session_and_owner_pages_do_not_join_a_pre_revocation_snapshot() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    for path in [
        "/v1/session",
        "/v1/collection",
        "/v1/cosmetics",
        "/v1/quests",
        "/v1/ranks",
    ] {
        let (token, session) = active_identity();
        let checks = Arc::new(AtomicUsize::new(0));
        let fills = Arc::new(AtomicUsize::new(0));
        let freeze = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let handler = {
            let checks = checks.clone();
            let fills = fills.clone();
            let freeze = freeze.clone();
            let release = release.clone();
            move |Path(rpc): Path<String>, Json(args): Json<Value>| {
                let checks = checks.clone();
                let fills = fills.clone();
                let session = session.clone();
                let freeze = freeze.clone();
                let release = release.clone();
                async move {
                    assert!(matches!(
                        rpc.as_str(),
                        "read_current_session" | "read_my_page_projection"
                    ));
                    let fill = args["p_fill"] == true;
                    let n = if fill {
                        fills.fetch_add(1, SeqCst)
                    } else {
                        checks.fetch_add(1, SeqCst)
                    };
                    if !fill && n >= 4 {
                        return Json(json!({"status":"fail","data":{"session":"unauthorized"}}));
                    }
                    if !fill && n == 3 {
                        freeze.notify_one();
                        release.notified().await;
                    }
                    if rpc == "read_current_session" {
                        return Json(session);
                    }
                    let version = if (fill && n == 0) || (!fill && n < 2) {
                        "a"
                    } else {
                        "b"
                    };
                    let mut data = json!({"session":session["data"],"version":version.repeat(64)});
                    if fill {
                        let mut page = json!({"items":[],"nextCursor":null});
                        if matches!(args["p_page"].as_str(), Some("ranks" | "quests")) {
                            page["accountId"] = session["data"]["accountId"].clone();
                        }
                        if args["p_page"] == "quests" {
                            page["utcDay"] = json!("2027-01-01");
                            page["daily"] = Value::Null;
                        }
                        data["projection"] = page;
                    }
                    Json(json!({"status":"success","data":data}))
                }
            }
        };
        let backend = Router::new().route("/rest/v1/rpc/{rpc}", post(handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
        let app = router(config(&format!("http://{addr}")).with_read_cache(true));
        for response in futures::future::join_all((0..16).map(|_| poll(&app, &token, path))).await {
            assert_eq!(response.status(), StatusCode::OK, "{path}");
        }
        assert_eq!(checks.load(SeqCst), 1);
        let alias = if path == "/v1/collection" {
            "/v1/inventory"
        } else {
            path
        };
        assert_eq!(poll(&app, &token, alias).await.status(), StatusCode::OK);
        let page = usize::from(path != "/v1/session");
        assert_eq!(fills.load(SeqCst), page);
        // A write on a different machine changes the next validator.
        assert_eq!(poll(&app, &token, path).await.status(), StatusCode::OK);
        assert_eq!(fills.load(SeqCst), 2 * page);
        let mut earlier = Box::pin(poll(&app, &token, path));
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                _ = freeze.notified() => {}
                _ = &mut earlier => panic!("expected delayed check"),
            }
            assert_eq!(
                poll(&app, &token, path).await.status(),
                StatusCode::UNAUTHORIZED
            );
        })
        .await
        .unwrap();
        release.notify_one();
        assert_eq!(
            earlier.await.status(),
            if page == 0 {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::OK
            }
        );
        assert_eq!(checks.load(SeqCst), 5);
        server.abort();
    }
}

#[tokio::test]
async fn later_lobby_callers_never_join_dispatched_authority() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    for path in [
        "/v1/supply/shop".to_owned(),
        "/v1/events".to_owned(),
        format!("/v1/events/{}", Uuid::new_v4()),
    ] {
        let (token, session) = active_identity();
        let checks = Arc::new(AtomicUsize::new(0));
        let dispatched = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let handler = {
            let checks = checks.clone();
            let dispatched = dispatched.clone();
            let release = release.clone();
            move |Path(rpc): Path<String>, Json(args): Json<Value>| {
                let checks = checks.clone();
                let dispatched = dispatched.clone();
                let release = release.clone();
                let session = session.clone();
                async move {
                    if rpc == "read_my_supply_shop" {
                        return Json(json!({"status":"success","data":{"pools":[]}}));
                    }
                    assert_ne!(args["p_fill"], true);
                    if checks.fetch_add(1, SeqCst) == 0 {
                        dispatched.notify_one();
                        release.notified().await;
                        if rpc == "read_my_shop_version" {
                            return Json(lobby_reply(&session, true, Value::Null));
                        }
                    }
                    Json(json!({"status":"fail","data":{"session":"unauthorized"}}))
                }
            }
        };
        let backend = Router::new().route("/rest/v1/rpc/{rpc}", post(handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
        let app = router(config(&format!("http://{addr}")).with_read_cache(true));
        let mut first = Box::pin(poll(&app, &token, &path));
        tokio::time::timeout(Duration::from_secs(5),async{
            tokio::select!{_=dispatched.notified()=>{},_=&mut first=>panic!("expected pending check")}
            assert_eq!(poll(&app,&token,&path).await.status(),StatusCode::UNAUTHORIZED);
        }).await.unwrap();
        release.notify_one();
        let _ = first.await;
        assert_eq!(checks.load(SeqCst), 2);
        server.abort();
    }
}

#[tokio::test]
async fn outsider_lobby_burst_shares_one_fill_and_checks_each_bearer() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let event = Uuid::new_v4();
    let callers: Vec<_> = (0..16).map(|_| active_identity()).collect();
    let sessions = Arc::new(callers.iter().cloned().collect::<HashMap<_, _>>());
    let checks = Arc::new(AtomicUsize::new(0));
    let fills = Arc::new(AtomicUsize::new(0));
    let projection = {
        let checks = checks.clone();
        let fills = fills.clone();
        move |headers: HeaderMap, Json(args): Json<Value>| {
            let token = bearer(&headers).unwrap();
            let Some(session) = sessions.get(&token) else {
                return std::future::ready(Json(
                    json!({"status":"fail","data":{"session":"unauthorized"}}),
                ));
            };
            let data = if args["p_fill"] == true {
                fills.fetch_add(1, SeqCst);
                json!({"handles":{"participants":{}},"lent":[]})
            } else {
                checks.fetch_add(1, SeqCst);
                Value::Null
            };
            let mut reply = lobby_reply(session, false, data);
            reply["data"]["publicLobby"] = json!(true);
            std::future::ready(Json(reply))
        }
    };
    let backend = Router::new()
        .route("/rest/v1/rpc/read_my_event_projection", post(projection))
        .route("/rest/v1/event", get(move || async move {
            Json(json!([{"id":event,"visibility":"open","state":"lobby","card_source":"constructed",
                "allow_custom_cards":false,"prizes":[],"messages":[]}]))
        }))
        .route("/rest/v1/event_participant", get(|| async { Json(json!([])) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
    let mut state = ApiState::new(config(&format!("http://{addr}")).with_read_cache(true));
    state.read_cache.isolate_event_changes();
    let app = router_with_state(state);
    let uri = format!("/v1/events/{event}");
    for response in
        futures::future::join_all(callers.iter().map(|(token, _)| poll(&app, token, &uri))).await
    {
        assert_eq!(body(response).await["data"]["event"]["id"], json!(event));
    }
    assert_eq!(checks.load(SeqCst), callers.len());
    assert_eq!(fills.load(SeqCst), 1);
    assert_eq!(
        poll(&app, &identity().0, &uri).await.status(),
        StatusCode::UNAUTHORIZED
    );
    server.abort();
}

#[tokio::test]
async fn metadata_burst_shares_one_fill_then_bypasses_it_for_pending_and_revoked_callers() {
    let (token, active) = catalogue_identity();
    let mut pending = active.clone();
    pending["data"]["state"] = json!("deletion_pending");
    let id = Uuid::new_v4();
    let check = "/rest/v1/rpc/read_current_session";
    let read = "/rest/v1/rpc/read_card_metadata";
    let page = json!({"status":"success","data":{"printings":[],"definitions":[{
        "definitionId":id,"oracleRef":"official","externalPrintingRef":"printing"
    }]}});
    let backend = Mock::new(vec![
        caller_step(check, &token, active),
        caller_step(
            read,
            &token,
            catalogue_fill(page.clone(), &json!(["standard"])),
        ),
        caller_step(check, &token, pending),
        caller_step(
            read,
            &token,
            json!({"status":"success","data":{"printings":[],"definitions":[]}}),
        ),
        caller_step(
            check,
            &token,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);
    let app = router(config(&backend.base).with_read_cache(true));
    let request = || {
        app.clone().oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/catalogue/metadata")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"printingIds":[],"definitionIds":[id]}).to_string(),
                ))
                .unwrap(),
        )
    };
    for response in futures::future::join_all((0..16).map(|_| request())).await {
        assert_eq!(body(response.unwrap()).await, page);
    }
    assert_eq!(
        body(request().await.unwrap()).await["data"]["definitions"],
        json!([])
    );
    assert_eq!(request().await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(backend.finish().len(), 5);
}

async fn catalogue_ids(app: &Router, token: &str, path: &str, id: Uuid) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"definitionIds":[id],"printingIds":[]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn resolve_rechecks_remote_revocation_and_bypasses_warm_labels_for_pending_deletion() {
    let (token, active) = active_identity();
    let mut pending = active.clone();
    pending["data"]["state"] = json!("deletion_pending");
    let id = Uuid::new_v4();
    let account = serde_json::from_value(active["data"]["accountId"].clone()).unwrap();
    let check = "/rest/v1/rpc/read_current_session";
    let rpc = "/rest/v1/rpc/read_my_catalogue";
    let labels = json!({"status":"success","data":{"cards":[{"id":id,"name":"Mountain","oracleRef":"oracle:1"}],"printings":[]}});
    let empty = json!({"status":"success","data":{"cards":[],"printings":[]}});
    let backend = Mock::new(vec![
        caller_step(check, &token, active.clone()),
        caller_step(rpc, &token, labels.clone()),
        caller_step(check, &token, active),
        caller_step(check, &token, pending),
        caller_step(rpc, &token, empty.clone()),
        caller_step(
            check,
            &token,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
    ]);
    let state = ApiState::new(config(&backend.base).with_read_cache(true));
    let app = router_with_state(state.clone());
    let read = || catalogue_ids(&app, &token, "/v1/catalogue/resolve", id);
    assert_eq!(body(read().await).await, labels);
    assert_eq!(body(read().await).await, labels);
    assert_eq!(body(read().await).await, empty);
    // A different machine revoked the session while this one's actor remained warm.
    state
        .read_cache
        .record_actor(&token, &RequestActor::for_test(Some(account), u64::MAX));
    assert_eq!(state.read_cache.cached_account_id(&token), Some(account));
    assert_eq!(read().await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(state.read_cache.cached_account_id(&token), None);
    assert_eq!(backend.finish().len(), 6);
}

#[tokio::test]
async fn metadata_and_search_separate_pilot_grants_and_revalidate_public_formats() {
    let (token, mut active) = active_identity();
    let mut hidden = active.clone();
    let mut pilot = active.clone();
    active["data"]["publicFormats"] = json!(["pilot", "standard"]);
    hidden["data"]["publicFormats"] = json!(["standard"]);
    pilot["data"]["publicFormats"] = Value::Null;
    let id = Uuid::new_v4();
    for search in [false, true] {
        let rpc = if search {
            "/rest/v1/rpc/search_cards_rich"
        } else {
            "/rest/v1/rpc/read_card_metadata"
        };
        let page = |visible: bool| {
            let card = json!({"definitionId":id,"oracleRef":"official","externalPrintingRef":"printing",
                "legalities": if visible { json!({"pilot":"legal"}) } else { json!({}) }});
            let data = if search {
                json!({"items":[card],"nextCursor":null})
            } else {
                json!({"definitions":[card],"printings":[]})
            };
            json!({"status":"success","data":data})
        };
        // Hide on another machine, grant and revoke without a catalogue reload.
        // The pilot must neither consume nor replace the public entry.
        let phases = [
            (&active, true, true),
            (&hidden, false, true),
            (&pilot, true, true),
            (&hidden, false, false),
            (&active, true, !search),
        ];
        let mut steps = Vec::new();
        for (session, visible, fill) in phases {
            steps.push(caller_step(
                "/rest/v1/rpc/read_current_session",
                &token,
                session.clone(),
            ));
            if fill {
                steps.push(caller_step(
                    rpc,
                    &token,
                    catalogue_fill(page(visible), &session["data"]["publicFormats"]),
                ));
            }
        }
        let backend = Mock::new(steps);
        let app = router(config(&backend.base).with_read_cache(true));
        for (_, visible, _) in phases {
            let response = if search {
                poll(&app, &token, "/v1/catalogue/cards").await
            } else {
                catalogue_ids(&app, &token, "/v1/catalogue/metadata", id).await
            };
            assert_eq!(body(response).await, page(visible));
        }
        backend.finish();
    }
}

#[tokio::test]
async fn pending_metadata_check_preserves_newer_dispatched_session_check() {
    metadata_and_newer_session_verdict(false).await;
}

#[tokio::test]
async fn metadata_401_middleware_preserves_newer_dispatched_session_check() {
    metadata_and_newer_session_verdict(true).await;
}

async fn metadata_and_newer_session_verdict(unauthorized: bool) {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use tokio::sync::Notify;
    let (token, mut pending) = active_identity();
    pending["data"]["state"] = json!("deletion_pending");
    let expected = if unauthorized {
        pending = json!({"status":"fail","data":{"session":"unauthorized"}});
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::OK
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new([Notify::new(), Notify::new()]);
    let release = Arc::new([Notify::new(), Notify::new()]);
    let handler = {
        let started = started.clone();
        let release = release.clone();
        move || {
            let index = calls.fetch_add(1, SeqCst);
            let (started, release, pending) = (started.clone(), release.clone(), pending.clone());
            async move {
                started[index].notify_one();
                release[index].notified().await;
                Json(pending)
            }
        }
    };
    let backend = Router::new()
        .route("/rest/v1/rpc/read_current_session", post(handler))
        .route(
            "/rest/v1/rpc/read_card_metadata",
            post(|| async {
                Json(json!({"status":"success","data":{"definitions":[],"printings":[]}}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, backend).await.unwrap() });
    let app = router(config(&format!("http://{addr}")).with_read_cache(true));
    tokio::time::timeout(Duration::from_secs(5),async {
        let mut metadata = Box::pin(catalogue_ids(&app,&token,"/v1/catalogue/metadata",Uuid::new_v4()));
        tokio::select!{_=started[0].notified()=>{},_=&mut metadata=>panic!("check must remain pending")}
        let mut session = Box::pin(poll(&app,&token,"/v1/session"));
        tokio::select!{_=started[1].notified()=>{},_=&mut session=>panic!("second check must dispatch")}
        release[0].notify_one();
        assert_eq!(metadata.await.status(), expected);
        assert!(futures::poll!(&mut session).is_pending());
        release[1].notify_one();
        let response = session.await;
        assert_eq!(response.status(), expected);
        if unauthorized {
            assert_eq!(body(response).await["data"]["session"], "unauthorized");
        } else {
            assert_eq!(body(response).await["data"]["state"], "deletion_pending");
        }
    }).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn metadata_full_hit_skips_second_permit_and_queued_miss_rechecks_expiry() {
    for warm in [true, false] {
        let (mut token, session) = catalogue_identity();
        let expiry = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3;
        if !warm {
            let parts: Vec<_> = token.split('.').collect();
            let mut claims: Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
            claims["exp"] = json!(expiry);
            token = format!(
                "{}.{}.{}",
                parts[0],
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap()),
                parts[2]
            );
        }
        let id = Uuid::new_v4();
        let started = Arc::new(tokio::sync::Notify::new());
        let (release, wait) = std::sync::mpsc::channel();
        let mut step = caller_step("/rest/v1/rpc/read_current_session", &token, session.clone());
        let dispatched = started.clone();
        step.reply = Some(Box::new(move |_| {
            dispatched.notify_one();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            serde_json::to_vec(&session).unwrap()
        }));
        let backend = Mock::new(vec![step]);
        let state = ApiState::new(config(&backend.base).with_read_cache(true));
        let permits = state.read_cache.lobby_read_permits.clone();
        let capacity = permits.available_permits() as u32;
        if warm {
            state.read_cache.put_metadata_definitions(&[(
                id,
                (
                    Arc::from(["standard".to_owned()]),
                    json!({"definitionId":id}),
                ),
            )]);
        }
        let app = router_with_state(state);
        let mut request = Box::pin(catalogue_ids(&app, &token, "/v1/catalogue/metadata", id));
        tokio::select! {_=started.notified()=>{},_=&mut request=>panic!("session check did not dispatch")}
        // Queue ahead of the fill while the live check owns its permit.
        let mut all = Box::pin(permits.acquire_many_owned(capacity));
        assert!(futures::poll!(&mut all).is_pending());
        release.send(()).unwrap();
        let held = all.await.unwrap();
        if warm {
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(2), request)
                    .await
                    .unwrap()
                    .status(),
                StatusCode::OK
            );
        } else {
            let deadline = UNIX_EPOCH + Duration::from_secs(expiry);
            tokio::select! {
                _=tokio::time::sleep(deadline.duration_since(SystemTime::now()).unwrap())=>{},
                _=&mut request=>panic!("miss must wait for admission"),
            }
            drop(held);
            assert_eq!(request.await.status(), StatusCode::UNAUTHORIZED);
        }
        assert_eq!(backend.finish().len(), 1);
    }
}

#[tokio::test]
async fn hidden_during_fill_then_restored_does_not_cache_missing_legalities() {
    let (token, session) = catalogue_identity();
    let id = Uuid::new_v4();
    for search in [false, true] {
        let rpc = if search {
            "/rest/v1/rpc/search_cards_rich"
        } else {
            "/rest/v1/rpc/read_card_metadata"
        };
        let page = |visible: bool| {
            let card = json!({"definitionId":id,"oracleRef":"official","externalPrintingRef":"printing",
                "legalities": if visible { json!({"standard":"legal"}) } else { json!({}) }});
            let data = if search {
                json!({"items":[card],"nextCursor":null})
            } else {
                json!({"printings":[],"definitions":[card]})
            };
            json!({"status":"success","data":data})
        };
        let check = || caller_step("/rest/v1/rpc/read_current_session", &token, session.clone());
        let backend = Mock::new(vec![
            check(),
            caller_step(rpc, &token, catalogue_fill(page(false), &json!([]))),
            check(),
            caller_step(
                rpc,
                &token,
                catalogue_fill(page(true), &json!(["standard"])),
            ),
            check(),
        ]);
        let app = router(config(&backend.base).with_read_cache(true));
        for visible in [false, true, true] {
            let response = if search {
                poll(&app, &token, "/v1/catalogue/cards").await
            } else {
                catalogue_ids(&app, &token, "/v1/catalogue/metadata", id).await
            };
            assert_eq!(body(response).await, page(visible));
        }
        assert_eq!(backend.finish().len(), 5);
    }
}
