//! The host places and retunes a bot without a removal or second entry hold.
use super::*;

#[tokio::test]
async fn event_bot_placement_and_tier_are_distinct_authenticated_commands() {
    let (token, _) = identity();
    let event = Uuid::new_v4();
    let participant = Uuid::new_v4();
    let backend = Mock::new(vec![
        caller_step(
            "/rest/v1/rpc/add_event_ai_bot_seat",
            &token,
            json!({"status":"success","data":{"participantId":participant,"seatIndex":5,"aiTier":"advanced"}}),
        ),
        caller_step(
            "/rest/v1/rpc/set_event_ai_bot_tier",
            &token,
            json!({"status":"success","data":{"participantId":participant,"aiTier":"normal"}}),
        ),
    ]);
    let app = router(config(&backend.base));
    for (suffix, input, status) in [
        ("", json!({"seatIndex":128}), StatusCode::BAD_REQUEST),
        (
            "/tier",
            json!({"participantId":participant,"aiTier":"invalid"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            "",
            json!({"seatIndex":5,"aiTier":"advanced","teamRef":"team_b"}),
            StatusCode::CREATED,
        ),
        (
            "/tier",
            json!({"participantId":participant,"aiTier":"normal"}),
            StatusCode::OK,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/events/{event}/bots{suffix}"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(input.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    let requests = backend.finish();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[0].2).unwrap(),
        json!({"p_event_id":event,"p_seat_index":5,"p_team_ref":"team_b","p_ai_tier":"advanced","p_pool_id":null})
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[1].2).unwrap(),
        json!({"p_event_id":event,"p_participant_id":participant,"p_ai_tier":"normal"})
    );
}
