//! Separate database connections stand in for independent API machines.
use super::{TestResult, account, connection, fixture, operation, set_auth_claims};
use serde_json::{Value, json};
use tokio_postgres::{Client, error::SqlState};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn presence_batches_preserve_newer_heartbeats_and_sign_out() -> TestResult {
    let writer = connection().await?;
    let reader = connection().await?;
    let (actor, subject) = account(&writer).await?;
    let (peer, peer_subject) = account(&writer).await?;
    let sql = "SELECT app.flush_account_presence($1)";
    let mut updates:Value=writer.query_one("SELECT jsonb_build_array(
        jsonb_build_object('account_id',$1::uuid,'status','away','observed_at',statement_timestamp()-interval '1 second'),
        jsonb_build_object('account_id',$2::uuid,'status','online','observed_at',statement_timestamp()-interval '2 seconds'),
        jsonb_build_object('account_id',$1::uuid,'status','online','observed_at',statement_timestamp()-interval '3 seconds'))",&[&actor,&peer]).await?.get(0);
    for (idx, owner) in [subject, peer_subject, subject].into_iter().enumerate() {
        let claims: Value = writer
            .query_one("SELECT test_fixture.claims_for_subject($1)", &[&owner])
            .await?
            .get(0);
        updates[idx]["session_id"] = claims["session_id"].clone();
        updates[idx]["expires_at"] = json!(chrono::Utc::now().timestamp() + 300);
    }
    set_auth_claims(&reader, subject).await?;
    assert_eq!(
        reader.query_one(sql, &[&updates]).await.unwrap_err().code(),
        Some(&SqlState::INSUFFICIENT_PRIVILEGE)
    );
    writer.batch_execute("SET ROLE service_role").await?;
    assert_eq!(
        writer.query_one(sql, &[&updates]).await?.get::<_, i32>(0),
        2
    );
    let status = "SELECT status FROM app.account_presence WHERE account_id=$1";
    let observer = connection().await?;
    assert_eq!(
        observer
            .query_one(status, &[&actor])
            .await?
            .get::<_, String>(0),
        "away"
    );
    observer.execute(
        "INSERT INTO app.friendship(account_low_id,account_high_id,requested_by_id,state,accepted_at)
         VALUES(least($1::uuid,$2::uuid),greatest($1,$2),$1,'accepted',clock_timestamp())",
        &[&actor,&peer],
    ).await?;
    reader
        .query_one(
            "SELECT set_config('request.headers',$1,false)",
            &[&json!({"x-presence-watermark":"1"}).to_string()],
        )
        .await?;
    let visible = "SELECT app.read_my_social_status($1)->'data'->'person'";
    let friend: Value = reader.query_one(visible, &[&peer]).await?.get(0);
    assert_eq!(friend["presence"], "online");
    assert!(friend.get("presenceAt").is_none());
    // The original page still says "friend". A newer observation must be
    // rechecked against the viewer's relationship at overlay time.
    let live = "SELECT count(*) FROM app.live_presence_updates($1,$2)";
    let mut recent = json!([updates[1]]);
    recent[0]["status"] = json!("away");
    recent[0]["observed_at"] = observer
        .query_one("SELECT to_jsonb(statement_timestamp())", &[])
        .await?
        .get(0);
    assert_eq!(
        writer
            .query_one(live, &[&actor, &recent])
            .await?
            .get::<_, i64>(0),
        1
    );
    observer.execute(
        "INSERT INTO app.block(blocker_id,blocked_id,created_at) VALUES($1,$2,clock_timestamp())",
        &[&peer,&actor],
    ).await?;
    let peer_session = connection().await?;
    set_auth_claims(&peer_session, peer_subject).await?;
    let newer: Value = peer_session
        .query_one("SELECT app.check_my_presence(false)", &[])
        .await?
        .get(0);
    assert_eq!(newer["data"]["session"]["accountId"], json!(peer));
    recent[0]["observed_at"] = newer["data"]["observed_at"].clone();
    assert_eq!(
        writer
            .query_one(live, &[&actor, &recent])
            .await?
            .get::<_, i64>(0),
        0
    );
    assert_eq!(writer.query_one(sql, &[&recent]).await?.get::<_, i32>(0), 1);
    let blocked: Option<Value> = reader.query_one(visible, &[&peer]).await?.get(0);
    if let Some(person) = blocked {
        assert!(person["presence"].is_null());
        assert!(person.get("presenceAt").is_none());
    }
    let observed: Value = reader
        .query_one("SELECT app.check_my_presence(false)", &[])
        .await?
        .get(0);
    assert_eq!(observed["data"]["session"]["accountId"], json!(actor));
    let mut pending = json!([updates[0]]);
    pending[0]["status"] = json!("online");
    pending[0]["observed_at"] = observed["data"]["observed_at"].clone();
    assert_eq!(
        writer.query_one(sql, &[&pending]).await?.get::<_, i32>(0),
        1
    );
    assert_eq!(
        writer.query_one(sql, &[&updates]).await?.get::<_, i32>(0),
        0
    );
    assert_eq!(
        observer
            .query_one(status, &[&actor])
            .await?
            .get::<_, String>(0),
        "online"
    );
    reader
        .query_one("SELECT app.check_my_presence(true)", &[])
        .await?;
    assert_eq!(
        writer.query_one(sql, &[&pending]).await?.get::<_, i32>(0),
        0
    );
    assert_eq!(
        observer
            .query_one(status, &[&actor])
            .await?
            .get::<_, String>(0),
        "offline"
    );
    let oversized = json!(vec![&pending[0]; 513]);
    assert_eq!(
        writer
            .query_one(sql, &[&oversized])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::INVALID_PARAMETER_VALUE)
    );
    let queued: Value = reader
        .query_one("SELECT app.check_my_presence(false)", &[])
        .await?
        .get(0);
    pending[0]["observed_at"] = queued["data"]["observed_at"].clone();
    let (viewer, _) = account(&observer).await?;
    assert_eq!(
        writer
            .query_one(live, &[&viewer, &pending])
            .await?
            .get::<_, i64>(0),
        0
    );
    observer.execute(
        "INSERT INTO app.friendship(account_low_id,account_high_id,requested_by_id,state,accepted_at)
         VALUES(least($1::uuid,$2::uuid),greatest($1,$2),$1,'accepted',clock_timestamp())",
        &[&actor,&viewer],
    ).await?;
    assert_eq!(
        reader
            .query_one(live, &[&viewer, &pending])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::INSUFFICIENT_PRIVILEGE)
    );
    assert_eq!(
        writer
            .query_one(live, &[&viewer, &pending])
            .await?
            .get::<_, i64>(0),
        1
    );
    let mut expired = pending.clone();
    expired[0]["expires_at"] = json!(1);
    assert_eq!(
        writer.query_one(sql, &[&expired]).await?.get::<_, i32>(0),
        0
    );
    let mut other = pending.clone();
    other[0]["session_id"] = updates[1]["session_id"].clone();
    assert_eq!(writer.query_one(sql, &[&other]).await?.get::<_, i32>(0), 0);
    observer
        .execute("DELETE FROM auth.sessions WHERE user_id=$1", &[&subject])
        .await?;
    assert_eq!(
        writer
            .query_one(live, &[&viewer, &pending])
            .await?
            .get::<_, i64>(0),
        0
    );
    assert_eq!(
        writer.query_one(sql, &[&pending]).await?.get::<_, i32>(0),
        0
    );
    assert_eq!(
        observer
            .query_one(status, &[&actor])
            .await?
            .get::<_, String>(0),
        "offline"
    );
    let rejected: Value = reader
        .query_one("SELECT app.check_my_presence(false)", &[])
        .await?
        .get(0);
    assert_eq!(rejected["data"]["session"], "unauthorized");
    Ok(())
}

async fn page(c: &Client, kind: &str) -> Result<Value, tokio_postgres::Error> {
    let row = c
        .query_one(
            "SELECT app.read_my_page_projection($1,NULL,100,NULL,NULL,false),
        app.read_my_page_projection($1,NULL,100,NULL,NULL,true)",
            &[&kind],
        )
        .await?;
    let proof: Value = row.get(0);
    let filled: Value = row.get(1);
    assert_eq!(proof["status"], "success", "{proof}");
    assert_eq!(filled["status"], "success", "{filled}");
    assert_eq!(proof["data"]["version"], filled["data"]["version"]);
    assert_eq!(proof["data"]["version"].as_str().unwrap().len(), 64);
    assert!(proof["data"].get("projection").is_none());
    Ok(filled["data"].clone())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn owner_page_versions_follow_remote_holds_catalogue_and_quest_visibility() -> TestResult {
    let writer = connection().await?;
    let reader = connection().await?;
    let (actor, subject, asset) = fixture(&writer).await?;
    set_auth_claims(&reader, subject).await?;
    let inventory = page(&reader, "inventory").await?;
    let cosmetics = page(&reader, "cosmetics").await?;
    let quests = page(&reader, "quests").await?;
    let ranks = page(&reader, "ranks").await?;
    let op = operation(&writer, actor).await?;
    let hold = Uuid::new_v4();
    writer.execute("INSERT INTO app.asset_hold(id,owner_id,purpose,commitment_ref,state,operation_id) VALUES($1,$2,'ante',$1::uuid::text,'held',$3)",&[&hold,&actor,&op]).await?;
    writer
        .execute(
            "INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) VALUES($1,$2,7)",
            &[&hold, &asset],
        )
        .await?;
    let changed = page(&reader, "inventory").await?;
    assert_ne!(changed["version"], inventory["version"]);
    assert_eq!(changed["projection"]["items"][0]["held"], "7");
    let first = Uuid::from_u128(1 + u128::from(Uuid::new_v4().as_u64_pair().1));
    writer.execute("INSERT INTO app.cosmetic(id,kind,asset_ref,state,display_name) VALUES($1,'dice','test:projection','active','Test dice')",&[&first]).await?;
    let changed = page(&reader, "cosmetics").await?;
    assert_ne!(changed["version"], cosmetics["version"]);
    assert!(
        changed["projection"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == json!(first))
    );
    let def:Uuid=writer.query_one("INSERT INTO app.quest_definition_revision(definition_key,revision,objective_ref,target,reward_coins) VALUES($1,'fixture','fixture:unavailable',3,500) RETURNING id",&[&Uuid::new_v4().to_string()]).await?.get(0);
    writer.execute("INSERT INTO app.quest_assignment(account_id,definition_id,source_day,assignment_ref,progress) VALUES($1,$2,'2026-01-01',$3,0)",&[&actor,&def,&Uuid::new_v4().to_string()]).await?;
    let changed = page(&reader, "quests").await?;
    assert_ne!(changed["version"], quests["version"]);
    assert!(changed["projection"]["items"][0]["objective"].is_null());
    assert_eq!(page(&reader, "ranks").await?["version"], ranks["version"]);
    writer
        .execute("DELETE FROM auth.sessions WHERE user_id=$1", &[&subject])
        .await?;
    for kind in ["inventory", "cosmetics", "quests", "ranks"] {
        let blocked: Value = reader
            .query_one(
                "SELECT app.read_my_page_projection($1,NULL,100,NULL,NULL,false)",
                &[&kind],
            )
            .await?
            .get(0);
        assert_eq!(blocked["data"]["session"], "unauthorized");
    }
    Ok(())
}
