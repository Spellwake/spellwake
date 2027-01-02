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
    let threads = "SELECT app.read_my_social_people('threads',NULL,NULL,100)->'data'->'items'->0";
    assert_eq!(
        reader.query_one(threads, &[]).await?.get::<_, Value>(0),
        friend
    );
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
        assert_eq!(person["canContact"], false);
        assert_eq!(
            reader.query_one(threads, &[]).await?.get::<_, Value>(0),
            person
        );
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
    let reference = match kind {
        "inventory" => Some("SELECT app.read_my_inventory_page(NULL,100)"),
        "cosmetics" => Some("SELECT app.read_my_cosmetic_catalogue(NULL,100)"),
        _ => None,
    };
    if let Some(sql) = reference {
        let direct: Value = c.query_one(sql, &[]).await?.get(0);
        assert_eq!(filled["data"]["projection"], direct["data"]);
    }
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

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn lobby_projections_follow_visibility_seats_handles_and_lending() -> TestResult {
    let c = connection().await?;
    let reader = connection().await?;
    let f = super::admission_integrity::fixture(&c, "open", true, 0).await?;
    let (borrower, sub) = account(&c).await?;
    let (viewer, outsider) = account(&c).await?;
    let event: Uuid = c.query_one(
        "INSERT INTO app.event(origin,host_account_id,title,play_mode,card_source,tournament_structure,
         table_profile_revision_id,target_seats,min_seats,state,format_id,visibility,created_at)
         SELECT 'player',$1,'Visibility','open','constructed','single_match',$2,2,2,'lobby',format_id,'invite_only',clock_timestamp()
         FROM app.match WHERE id=$3 RETURNING id",&[&f.actor,&f.profile,&f.match_id]).await?.get(0);
    let directory = "SELECT app.read_my_directory_projection('open','lobby',100,true)";
    let detail = "SELECT app.read_my_event_projection($1,true)";
    let contains = |response: &Value| {
        response["data"]["projection"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == json!(event))
    };
    set_auth_claims(&reader, sub).await?;
    let hidden: Value = reader.query_one(directory, &[]).await?.get(0);
    assert!(!contains(&hidden));
    let denied: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_eq!(denied["status"], "fail");
    let seat: Uuid = c
        .query_one(
            "INSERT INTO app.event_participant(event_id,account_id,controller_kind,seat_index)
        VALUES($1,$2,'human',0) RETURNING id",
            &[&event, &borrower],
        )
        .await?
        .get(0);
    let joined: Value = reader.query_one(directory, &[]).await?.get(0);
    assert!(contains(&joined));
    assert_eq!(joined["data"]["shared"], false);
    let initial: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_eq!(initial["data"]["projection"]["lent"], json!([]));
    c.execute("INSERT INTO app.event_lent_deck(event_id,host_account_id,participant_id,deck_id,deck_revision_id)
       SELECT $1,$2,$3,deck_id,id FROM app.deck_revision WHERE id=$4",&[&event,&f.actor,&seat,&f.revision]).await?;
    let loan: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_ne!(loan["data"]["version"], initial["data"]["version"]);
    assert_eq!(
        loan["data"]["projection"]["lent"][0]["deck_revision_id"],
        json!(f.revision)
    );
    c.execute(
        "UPDATE app.deck SET name='Renamed loan' WHERE current_revision_id=$1",
        &[&f.revision],
    )
    .await?;
    let renamed: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_ne!(renamed["data"]["version"], loan["data"]["version"]);
    assert_eq!(
        renamed["data"]["projection"]["lent"][0]["deck"]["name"],
        "Renamed loan"
    );
    c.execute(
        "UPDATE app.event_participant SET dropped=true,active_commitment=false WHERE id=$1",
        &[&seat],
    )
    .await?;
    let dropped: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_eq!(dropped["data"]["projection"]["lent"], json!([]));
    set_auth_claims(&reader, outsider).await?;
    let outside: Value = reader.query_one(directory, &[]).await?.get(0);
    assert!(!contains(&outside));
    c.execute(
        "UPDATE app.event SET visibility='open' WHERE id=$1",
        &[&event],
    )
    .await?;
    let public: Value = reader.query_one(directory, &[]).await?.get(0);
    assert!(contains(&public));
    assert_eq!(public["data"]["shared"], true);
    let public_detail: Value = reader.query_one(detail, &[&event]).await?.get(0);
    // The viewer remains a nonfriend and the event row itself is untouched.
    let check =
        "SELECT app.read_my_directory_projection('open','lobby',100,false)->'data'->>'version'";
    assert_eq!(public_detail["data"]["publicLobby"], true);
    assert_eq!(dropped["data"]["publicLobby"], false);
    let check_version: String = reader.query_one(check, &[]).await?.get(0);
    assert_eq!(public["data"]["version"], check_version);
    let (newcomer, _) = account(&c).await?;
    c.execute(
        "INSERT INTO app.event_participant(event_id,account_id,controller_kind,seat_index)
        VALUES($1,$2,'human',1)",
        &[&event, &newcomer],
    )
    .await?;
    let joined: String = reader.query_one(check, &[]).await?.get(0);
    assert_ne!(public["data"]["version"], joined);
    let new_handle = format!("seat_{}", &Uuid::new_v4().simple().to_string()[..16]);
    c.execute(
        "UPDATE app.account SET username=$2 WHERE id=$1",
        &[&newcomer, &new_handle],
    )
    .await?;
    let edited: String = reader.query_one(check, &[]).await?.get(0);
    assert_ne!(edited, joined);
    c.execute(
        "INSERT INTO app.event_prize_slot(event_id,target_rank,source_kind,quantity)
               VALUES($1,1,'system_coin_pool',1)",
        &[&event],
    )
    .await?;
    let prize: String = reader.query_one(check, &[]).await?.get(0);
    assert_ne!(prize, edited);
    c.execute(
        "UPDATE app.event_participant SET dropped=true,active_commitment=false
               WHERE event_id=$1 AND account_id=$2",
        &[&event, &newcomer],
    )
    .await?;
    let left: String = reader.query_one(check, &[]).await?.get(0);
    assert_ne!(left, prize);
    let handle = format!("test_{}", &Uuid::new_v4().simple().to_string()[..16]);
    c.execute(
        "UPDATE app.account SET username=$2 WHERE id=$1",
        &[&f.actor, &handle],
    )
    .await?;
    let host_changed: String = reader.query_one(check, &[]).await?.get(0);
    assert_ne!(host_changed, left);
    let updated: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_ne!(updated["data"]["version"], public_detail["data"]["version"]);
    assert_eq!(
        updated["data"]["projection"]["handles"]["hostUsername"],
        handle
    );
    c.execute(
        "UPDATE app.event SET visibility='friends_only' WHERE id=$1",
        &[&event],
    )
    .await?;
    assert!(!contains(&reader.query_one(directory, &[]).await?.get(0)));
    c.execute("INSERT INTO app.friendship(account_low_id,account_high_id,requested_by_id,state,accepted_at)
        VALUES(least($1::uuid,$2::uuid),greatest($1,$2),$1,'accepted',now())",&[&viewer,&f.actor]).await?;
    let friends: Value = reader.query_one(directory, &[]).await?.get(0);
    assert!(contains(&friends));
    assert_eq!(friends["data"]["shared"], false);
    c.execute(
        "UPDATE app.friendship SET state='removed',accepted_at=NULL WHERE requested_by_id=$1",
        &[&viewer],
    )
    .await?;
    assert!(!contains(&reader.query_one(directory, &[]).await?.get(0)));
    assert_eq!(public_detail["data"]["projection"]["lent"], json!([]));
    c.execute(
        "UPDATE app.event SET visibility='invite_only' WHERE id=$1",
        &[&event],
    )
    .await?;
    let revoked: Value = reader.query_one(detail, &[&event]).await?.get(0);
    assert_eq!(revoked["status"], "fail");
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn projection_writers_skip_busy_shards_in_opposite_owner_order() -> TestResult {
    let first = connection().await?;
    let second = connection().await?;
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let bump = "SELECT app.bump_read_generation('participation',$1)";
    for owner in [a, b] {
        first.query_one(bump, &[&owner]).await?;
    }
    for c in [&first, &second] {
        c.batch_execute("BEGIN; SET LOCAL lock_timeout='1s'")
            .await?;
    }
    first.query_one(bump, &[&a]).await?;
    second.query_one(bump, &[&b]).await?;
    first.query_one(bump, &[&b]).await?;
    second.query_one(bump, &[&a]).await?;
    second.batch_execute("COMMIT").await?;
    first.batch_execute("COMMIT").await?;
    for owner in [a, b] {
        let sum: i64 = first
            .query_one(
                "SELECT sum(generation)::bigint FROM app.read_generation WHERE owner_id=$1",
                &[&owner],
            )
            .await?
            .get(0);
        assert_eq!(sum, 3);
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn online_read_ddl_releases_each_table_before_waiting_on_writers() -> TestResult {
    let writer = connection().await?;
    let deploy = connection().await?;
    let pid: i32 = deploy
        .query_one("SELECT pg_backend_pid()", &[])
        .await?
        .get(0);
    // Reapply the actual migrations in a private database. Force the dangerous
    // order even if a deploy happens to visit the tables in writer order.
    for (reset, first, second, free_step, blocked_step) in [
        (
            "DROP INDEX app.room_nonclosed_poll, app.provider_pending_webhook_age",
            "provider_event",
            "room",
            include_str!("../../supabase/migrations/20270102124655_open_room_poll.sql"),
            include_str!("../../supabase/migrations/20270102124705_pending_evidence_age.sql"),
        ),
        (
            "DROP TRIGGER shop_generation ON app.sealed_product_sheet;
             DROP TRIGGER shop_generation ON app.sealed_product",
            "sealed_product_sheet",
            "sealed_product",
            include_str!(
                "../../supabase/migrations/20270102044501_sealed_product_shop_generation.sql"
            ),
            include_str!(
                "../../supabase/migrations/20270102044500_sealed_product_sheet_shop_generation.sql"
            ),
        ),
        (
            "DROP INDEX app.event_host_directory, app.event_public_directory, app.event_participant_viewer",
            "event",
            "event_participant",
            include_str!(
                "../../supabase/migrations/20270102045942_directory_participant_index.sql"
            ),
            include_str!("../../supabase/migrations/20270102045944_event_directory_indexes.sql"),
        ),
    ] {
        deploy.batch_execute(reset).await?;
        writer
            .batch_execute(&format!(
                "BEGIN; LOCK TABLE app.{first} IN ROW EXCLUSIVE MODE"
            ))
            .await?;
        deploy.batch_execute(free_step).await?;
        let finish_writer = async {
            loop {
                let waiting: bool = writer
                    .query_one("SELECT pg_backend_pid()=ANY(pg_blocking_pids($1))", &[&pid])
                    .await?
                    .get(0);
                if waiting {
                    break;
                }
                tokio::task::yield_now().await;
            }
            writer
                .batch_execute(&format!(
                    "LOCK TABLE app.{second} IN ROW EXCLUSIVE MODE NOWAIT; COMMIT"
                ))
                .await
        };
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            tokio::try_join!(deploy.batch_execute(blocked_step), finish_writer)
        })
        .await??;
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn rich_pages_keep_ties_order_and_refill_sparse_searches() -> TestResult {
    let c = connection().await?;
    let (_, subject) = account(&c).await?;
    let prefix = Uuid::new_v4().simple().to_string();
    let set = Uuid::new_v4();
    c.execute(
        "INSERT INTO app.card_set(id,external_set_ref,name) VALUES($1,$2,$2)",
        &[&set, &prefix],
    )
    .await?;
    let mut ids = Vec::new();
    for rank in 1..=5_i32 {
        let def = Uuid::new_v4();
        let name = format!("{prefix} {rank}");
        c.execute(
            "INSERT INTO app.card_definition(id,oracle_ref,name,edhrec_rank) VALUES($1,$2,$2,$3)",
            &[&def, &name, &rank],
        )
        .await?;
        // The highest-ranked definition has no printing. The first page
        // must fall through to later candidates before calculating its cursor.
        if rank > 1 {
            let id = Uuid::new_v4();
            c.execute("INSERT INTO app.printing(id,definition_id,set_id,external_printing_ref,rarity,finish)
                VALUES($1,$2,$3,$4,'common','nonfoil')", &[&id,&def,&set,&name]).await?;
            ids.push(id);
        }
    }
    set_auth_claims(&c, subject).await?;
    for unique in [false, true] {
        let mut after: Option<Uuid> = None;
        for page in ids.chunks(2) {
            let response: Value = c
                .query_one(
                    "SELECT app.search_cards_rich($1,NULL,NULL,NULL,$2,2,$3)",
                    &[&prefix, &after, &unique],
                )
                .await?
                .get(0);
            let data = &response["data"];
            assert_eq!(data["items"][0]["printingId"], json!(page[0]));
            assert_eq!(data["items"][1]["printingId"], json!(page[1]));
            assert_eq!(data["nextCursor"], json!(page[1]));
            after = Some(page[1]);
        }
    }
    let metadata: Value = c
        .query_one(
            "SELECT app.read_card_metadata($1,'{}')",
            &[&vec![ids[2], ids[0], ids[2]]],
        )
        .await?
        .get(0);
    let rows = metadata["data"]["printings"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["printingId"], json!(ids[0].min(ids[2])));
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn rich_legalities_follow_remote_format_hiding_and_pilot_grants() -> TestResult {
    let admin = connection().await?;
    let f = super::admission_integrity::fixture(&admin, "collection", true, 0).await?;
    let set: Uuid = admin
        .query_one(
            "SELECT set_id FROM app.printing WHERE id=$1",
            &[&f.printing],
        )
        .await?
        .get(0);
    let row = admin.query_one("INSERT INTO app.private_pilot_profile(profile_id,format_id,release_id,hide_format,commander)
        SELECT $1,format_id,$2,false,true FROM app.match WHERE id=$3 RETURNING format_id", &[&f.profile,&f.release,&f.match_id]).await?;
    let format: Uuid = row.get(0);
    let key = format.to_string();
    let subject = admin
        .query_one(
            "SELECT auth_subject FROM app.account WHERE id=$1",
            &[&f.actor],
        )
        .await?
        .get(0);
    let reader = connection().await?;
    set_auth_claims(&reader, subject).await?;
    reader
        .batch_execute(r#"SET request.headers='{"x-catalogue-visibility":"1"}'"#)
        .await?;
    let read = "SELECT app.read_current_session()->'data'->'publicFormats',
        app.read_card_metadata(ARRAY[$1::uuid],ARRAY[$2::uuid])->'data',
        app.search_cards_rich(NULL,NULL,NULL,$3,NULL,10,false)->'data',
        app.search_cards_rich(NULL,$4,NULL,$3,NULL,10,false)->'data'->'items'";
    for (stage, visible) in [
        ("public", true),
        ("hidden", false),
        ("pilot", true),
        ("revoked", false),
        ("restored", true),
    ] {
        match stage {
            "hidden" | "restored" => {
                admin
                    .execute(
                        "UPDATE app.private_pilot_profile SET hide_format=$2 WHERE profile_id=$1",
                        &[&f.profile, &!visible],
                    )
                    .await?;
            }
            "pilot" => {
                admin.execute("INSERT INTO app.commander_pilot_member(release_id,account_id) VALUES($1,$2)", &[&f.release,&f.actor]).await?;
            }
            "revoked" => {
                admin.execute("DELETE FROM app.commander_pilot_member WHERE release_id=$1 AND account_id=$2", &[&f.release,&f.actor]).await?;
            }
            _ => {}
        }
        let row = reader
            .query_one(read, &[&f.printing, &f.definition, &set, &format])
            .await?;
        let scope: Value = row.get(0);
        if stage == "pilot" {
            assert!(scope.is_null());
        } else {
            assert_eq!(
                scope.as_array().unwrap().contains(&json!(key)),
                visible,
                "{stage}"
            );
        }
        let metadata: Value = row.get(1);
        let search: Value = row.get(2);
        for fill in [&metadata, &search] {
            assert_eq!(fill.get("publicFormats"), Some(&scope), "{stage}");
        }
        let items = &search["items"];
        let filtered: Value = row.get(3);
        for card in [
            &metadata["printings"][0],
            &metadata["definitions"][0],
            &items[0],
        ] {
            assert_eq!(card["definitionId"], json!(f.definition), "{stage}");
            assert_eq!(
                card["legalities"].get(&key),
                visible.then_some(&json!("legal")),
                "{stage}"
            );
        }
        assert_eq!(
            filtered.as_array().unwrap().len(),
            usize::from(visible),
            "{stage}"
        );
        if visible {
            assert_eq!(filtered[0]["legalities"][&key], "legal");
        }
    }
    Ok(())
}
