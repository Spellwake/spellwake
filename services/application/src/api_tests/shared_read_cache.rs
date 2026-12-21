//! Bounded shared-read cache behavior: verified-caller gating, canonical keys,
//! invalidation on supply purchases, and private custom-card exclusion.
use super::*;

fn active_identity() -> (String, Value) {
    let (token, mut session) = identity();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(Uuid::new_v4());
    (token, session)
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

    let backend = Mock::new(vec![
        // 1. Caller A miss -> hits read_set_supply_shop
        caller_step(
            "/rest/v1/rpc/read_set_supply_shop",
            &token_a,
            shop_v1.clone(),
        ),
        // 2. Caller B hit -> verifies token B once via read_current_session
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_b,
            session_b.clone(),
        ),
        // 3. Unauthorized caller -> verifies token via read_current_session and fails 401
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_unauth,
            json!({"status":"fail","data":{"session":"unauthorized"}}),
        ),
        // 4. Caller A buys sealed product -> resolves actor + service RPC -> invalidates cache
        caller_step(
            "/rest/v1/rpc/read_current_session",
            &token_a,
            session_a.clone(),
        ),
        Step::json(
            "/rest/v1/rpc/buy_sealed_product",
            json!({"status":"success","data":{"receiptId":Uuid::new_v4()}}),
        ),
        // 5. Caller B reads supply shop after invalidation -> cache miss -> hits read_set_supply_shop again
        caller_step(
            "/rest/v1/rpc/read_set_supply_shop",
            &token_b,
            shop_v2.clone(),
        ),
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

    // 2b. Second hit for Caller B within 10s uses verified_tokens (0 DB calls!)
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
    assert_eq!(
        body(r2b).await["data"]["pools"][0]["remainingPackUnits"],
        100
    );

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

    assert_eq!(backend.finish().len(), 6);
}

#[tokio::test]
async fn card_metadata_caches_canonical_id_order_and_catalogue_skips_custom_cards() {
    let (token, session) = active_identity();
    let id1 = Uuid::from_u128(10);
    let id2 = Uuid::from_u128(20);
    let custom_id = Uuid::from_u128(30);

    let meta_body = json!({"status":"success","data":{"printings":[],"definitions":[{"definitionId":id1},{"definitionId":id2}]}});
    let official_catalogue = json!({
        "status":"success",
        "data":{
            "cards":[
                {"id":id1,"name":"Lightning Bolt","oracleRef":"4457ed35-7c10-48c8-9776-456485fdf070"},
                {"id":id2,"name":"Mountain","oracleRef":"a3fb7228-e76b-4e96-a40e-20b5fed75685"}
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
        // 1. card_metadata miss with [id2, id1]
        caller_step("/rest/v1/rpc/read_card_metadata", &token, meta_body),
        // 2. card_metadata hit with [id1, id2] -> verifies session once (then cached for 10s)
        caller_step("/rest/v1/rpc/read_current_session", &token, session),
        // 3. catalogue/resolve miss with official [id2, id1]
        caller_step("/rest/v1/rpc/read_my_catalogue", &token, official_catalogue),
        // 4. catalogue/resolve hit with official [id1, id2] -> 0 DB calls (token already verified!)
        // 5. catalogue/resolve with custom card -> NOT cached, so two calls hit DB twice
        caller_step(
            "/rest/v1/rpc/read_my_catalogue",
            &token,
            custom_catalogue.clone(),
        ),
        caller_step("/rest/v1/rpc/read_my_catalogue", &token, custom_catalogue),
    ]);

    let app = router(config(&backend.base).with_read_cache(true));

    // 1 & 2: card_metadata canonical ordering
    for defs in [[id2, id1], [id1, id2]] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/catalogue/metadata")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"printingIds":[],"definitionIds":defs}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // 3 & 4: official catalogue/resolve caches across orderings
    for defs in [[id2, id1], [id1, id2]] {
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
    }

    // 5: custom card never enters global cache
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

    assert_eq!(backend.finish().len(), 5);
}
