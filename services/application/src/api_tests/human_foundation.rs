//! Router/source protocol tests supplement the real511-case database qualification.
use super::*;
async fn post(app: Router, token: &str, path: &str, body: String) -> Response {
    app.oneshot(
        Request::builder()
            .method("POST")
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap(),
    )
    .await
    .unwrap()
}
#[tokio::test]
async fn human_writes_mount_ballot_operation_with_source_parameters() {
    let (token, mut session) = identity();
    let owner = Uuid::new_v4();
    let target = Uuid::new_v4();
    let resource = Uuid::new_v4();
    let request = Uuid::new_v4();
    let revision = Uuid::new_v4();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(owner);
    let ack = json!({"resourceId":target,"approvals":"2"});
    let expected = json!({
        "p_subject": session["data"]["subjectId"],
        "p_session": session["data"]["sessionId"],
        "p_request": request,
        "p_season": target,
        "p_sets": [revision, resource]
    });
    let payload = json!({"requestId":request,"setIds":[revision,resource]});
    let backend = Mock::new(vec![
        caller_step("/rest/v1/rpc/read_current_session", &token, session),
        Step::json(
            "/rest/v1/rpc/replace_supply_ballot_command",
            json!({"status":"success","data":ack}),
        ),
    ]);
    let app = router(config(&backend.base));
    let response = post(
        app,
        &token,
        &format!("/v1/seasons/{target}/ballot"),
        payload.to_string(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let value: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1_048_576).await.unwrap()).unwrap();
    assert_eq!(&value["data"], &ack);
    let seen = backend.finish();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&seen[1].2).unwrap(),
        expected
    );
}
#[tokio::test]
async fn human_commands_reject_duplicate_sets_without_io() {
    let id = Uuid::new_v4();
    let backend = Mock::new(vec![]);
    let app = router(config(&backend.base));
    let response = post(
        app,
        "untouched",
        &format!("/v1/seasons/{id}/ballot"),
        json!({"requestId":id,"setIds":[id,id]}).to_string(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(backend.finish().is_empty());
}
#[tokio::test]
async fn human_history_mounts_all_reads_with_original_bearer_owner_target_and_cursor_context() {
    let (token, mut session) = identity();
    let owner = Uuid::new_v4();
    let target = Uuid::new_v4();
    let seat = Uuid::new_v4();
    let format = Uuid::new_v4();
    let profile = Uuid::new_v4();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(owner);
    let page = json!({"accountId":owner,"items":[],"nextCursor":null});
    let scoped = json!({"accountId":owner,"matchId":target,"items":[],"nextCursor":null});
    let summary = json!({"id":target,"formatId":format,"profileId":profile,"mode":"collection","competitive":false,"structure":"bo1","state":"completed","revision":"2","startedAt":"2026-01-01T00:00:00Z","currentGameId":null,"reservedGameId":null,"availability":"available","availabilityRevision":"0"});
    let detail = json!({"accountId":owner,"match":summary,"ownSeatId":seat,"result":{"id":Uuid::new_v4(),"outcome":"win","committedAt":"2026-01-01T00:01:00Z","rankingFormatId":null,"rankSequence":null,"winnerSeatIds":[seat],"terminalKind":"bank_forfeit"}});
    let cases = vec![
        (
            "/v1/matches".to_owned(),
            "read_my_matches",
            page.clone(),
            json!({"p_after":null,"p_limit":50}),
        ),
        (
            format!("/v1/matches/{target}"),
            "read_match_metadata",
            detail,
            json!({"p_match":target}),
        ),
        (
            format!("/v1/matches/{target}/games"),
            "read_match_games",
            json!({"accountId":owner,"matchId":target,"items":[{"id":Uuid::new_v4(),"contextId":null,"gameIndex":"0","state":"canceled","acceptedRevision":"0","result":null}],"nextCursor":null}),
            json!({"p_match":target,"p_after":null,"p_limit":50}),
        ),
        (
            format!("/v1/matches/{target}/seats"),
            "read_match_seats",
            scoped.clone(),
            json!({"p_match":target,"p_after":null,"p_limit":50}),
        ),
        (
            format!("/v1/matches/{target}/decisions"),
            "read_my_match_decisions",
            scoped,
            json!({"p_match":target,"p_after":null,"p_limit":50}),
        ),
        (
            "/v1/competitive-results".to_owned(),
            "read_my_competitive_results",
            page.clone(),
            json!({"p_after":null,"p_limit":50,"p_format":null,"p_season":null}),
        ),
        (
            "/v1/daily-wins".to_owned(),
            "read_my_daily_wins",
            page,
            json!({"p_after":null,"p_limit":50}),
        ),
        (
            format!("/v1/seasons/{target}/ballot"),
            "read_supply_ballot",
            json!({"accountId":owner,"seasonId":target,"cutoff":"2026-12-25T00:00:00Z","openedAt":"2026-10-01T00:00:00Z","isOpen":true,"canVote":false,"qualifies":false,"approvedSetIds":[],"publication":null,"items":[],"nextCursor":null}),
            json!({"p_season":target,"p_after":null,"p_limit":50}),
        ),
    ];
    let mut steps = vec![];
    for (_, function, data, _) in &cases {
        for foreign in [false, true] {
            let mut data = data.clone();
            if foreign {
                data["accountId"] = json!(Uuid::new_v4());
            }
            steps.push(caller_step(
                "/rest/v1/rpc/read_current_session",
                &token,
                session.clone(),
            ));
            steps.push(caller_step(
                &format!("/rest/v1/rpc/{function}"),
                &token,
                json!({"status":"success","data":data}),
            ));
        }
    }
    let backend = Mock::new(steps);
    let app = router(config(&backend.base));
    for (path, _, _, _) in &cases {
        for status in [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE] {
            let r = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(r.status(), status, "{path}");
            assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        }
    }
    let seen = backend.finish();
    assert_eq!(seen.len(), 32);
    for (index, (_, _, _, params)) in cases.iter().enumerate() {
        for offset in [1, 3] {
            assert_eq!(
                serde_json::from_slice::<Value>(&seen[index * 4 + offset].2).unwrap(),
                *params
            );
        }
    }
}
#[tokio::test]
async fn human_special_acknowledgments_are_objects_in_direct_success() {
    let (token, mut session) = identity();
    let owner = Uuid::new_v4();
    let target = Uuid::new_v4();
    let request = Uuid::new_v4();
    session["data"]["state"] = json!("active");
    session["data"]["accountId"] = json!(owner);
    let backend = Mock::new(vec![
        caller_step("/rest/v1/rpc/read_current_session", &token, session),
        Step::json(
            "/rest/v1/rpc/replace_supply_ballot_command",
            json!({"status":"success","data":[target, "0"]}),
        ),
    ]);
    let app = router(config(&backend.base));
    let response = post(
        app,
        &token,
        &format!("/v1/seasons/{target}/ballot"),
        json!({"requestId":request,"setIds":[]}).to_string(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(backend.finish().len(), 2);
}
