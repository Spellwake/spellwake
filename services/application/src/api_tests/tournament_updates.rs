use super::*;

#[tokio::test]
async fn tournament_updates_only_preserve_the_authenticated_live_seat() {
    let (token, _) = identity();
    let event = Uuid::new_v4();
    let seat = json!({
        "eventId":event, "state":"lobby", "tournamentStructure":"swiss",
        "participantId":Uuid::new_v4(), "isHost":false, "hostIsSpectator":false
    });
    let session = |active: Value| {
        caller_step(
            "/rest/v1/rpc/read_my_active_session",
            &token,
            json!({"status":"success","data":{"activeMatch":null,"activeSyncEvent":active}}),
        )
    };
    let action = |rpc: &str| {
        caller_step(
            &format!("/rest/v1/rpc/{rpc}"),
            &token,
            json!({"status":"success","data":{"eventId":event}}),
        )
    };
    let mut host = seat.clone();
    host["participantId"] = Value::Null;
    host["isHost"] = json!(true);
    host["hostIsSpectator"] = json!(true);
    let mut steps = vec![
        session(seat.clone()),
        action("set_event_ready"),
        session(seat.clone()),
        action("trigger_event_countdown"),
        session(host),
        action("start_event"),
    ];
    for (key, value) in [
        ("eventId", json!(Uuid::new_v4())),
        ("participantId", Value::Null),
        ("tournamentStructure", json!("single_match")),
        ("state", json!("completed")),
    ] {
        let mut invalid = seat.clone();
        invalid[key] = value;
        steps.push(session(invalid));
    }
    steps.push(session(Value::Null));
    let count = steps.len();
    let backend = Mock::new(steps);
    let mut cfg = config(&backend.base);
    cfg.min_play_version = Some(client_version::Version::release_floor(None).unwrap());
    let app = router(cfg);
    let send = |suffix: &str, input: Value| {
        app.clone().oneshot(
            Request::post(format!("/v1/events/{event}/{suffix}"))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(input.to_string()))
                .unwrap(),
        )
    };
    for (suffix, input) in [
        ("ready", json!({"ready":true})),
        ("countdown", json!({"cancel":false})),
        ("start", json!({})),
    ] {
        let response = send(suffix, input).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{suffix}");
    }
    // A join is always a new admission, even if the event id matches.
    for suffix in ["join", "start", "start", "start", "start", "start"] {
        let response = send(suffix, json!({})).await.unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(body(response).await["data"]["update"], "required");
    }
    assert_eq!(backend.finish().len(), count);
}
