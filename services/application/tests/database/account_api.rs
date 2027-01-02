//! The HTTP facade delegates to the existing single transactional writer.
use super::{TestResult, account, auth_admission::slots, connection, seed_auth_authority};
use serde_json::{Value, json};
use tokio_postgres::{Client, error::SqlState};
use uuid::Uuid;

async fn subject(
    client: &Client,
) -> Result<(Uuid, Uuid), Box<dyn std::error::Error + Send + Sync>> {
    let subject = Uuid::new_v4();
    client
        .execute("INSERT INTO auth.users(id) VALUES($1)", &[&subject])
        .await?;
    Ok((subject, seed_auth_authority(client, subject).await?))
}
async fn command(
    client: &Client,
    subject: Uuid,
    session: Uuid,
    username: &str,
    defaults: [Uuid; 3],
) -> Result<Value, tokio_postgres::Error> {
    client
        .batch_execute("RESET ROLE; SET ROLE service_role")
        .await?;
    let [back, sleeve, dice] = defaults;
    Ok(client
        .query_one(
            "SELECT app.register_account_command($1,$2,$3,$4,$5,$6)",
            &[&subject, &session, &username, &back, &sleeve, &dice],
        )
        .await?
        .get(0))
}

async fn versions(client: &Client) -> Result<(Value, Value), tokio_postgres::Error> {
    let row = client
        .query_one(
            "SELECT app.read_my_projection_version(false), app.read_my_projection_version(true)",
            &[],
        )
        .await?;
    let version = |context: Value| {
        assert_eq!(context["status"], "success");
        assert_eq!(context["data"]["version"].as_str().unwrap().len(), 64);
        context["data"]["version"].clone()
    };
    Ok((version(row.get(0)), version(row.get(1))))
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn summary_access_tracks_remote_deletion_and_both_reads_reject_revoked_sessions() -> TestResult
{
    let admin = connection().await?;
    let caller = connection().await?;
    let (viewer, subject) = account(&admin).await?;
    let (player, owner) = account(&admin).await?;
    super::set_auth_claims(&caller, subject).await?;
    let check = "SELECT app.read_player_summary_access($1)";
    let access: Value = caller.query_one(check, &[&player]).await?.get(0);
    assert_eq!(access["data"]["session"]["accountId"], json!(viewer));
    assert_eq!(access["data"]["shared"], true);
    assert!(access["data"]["projection"].is_null());
    let session: Uuid = serde_json::from_value(access["data"]["session"]["sessionId"].clone())?;
    admin.execute("UPDATE app.account SET state='deletion_pending',deletion_requested_at=statement_timestamp() WHERE id=$1", &[&player]).await?;
    for sql in [check, "SELECT app.read_player_public_summary($1)"] {
        let denied: Value = caller.query_one(sql, &[&player]).await?.get(0);
        assert_eq!(
            denied,
            json!({"status":"fail","data":{"player":"unavailable"}})
        );
    }
    super::set_auth_claims(&caller, owner).await?;
    let own: Value = caller.query_one(check, &[&player]).await?.get(0);
    assert_eq!(own["data"]["session"]["accountId"], json!(player));
    assert_eq!(own["data"]["shared"], false);
    super::set_auth_claims(&caller, subject).await?;
    admin
        .execute("DELETE FROM auth.sessions WHERE id=$1", &[&session])
        .await?;
    let row = caller
        .query_one(
            "SELECT app.read_player_summary_access($1),app.read_my_formats(NULL,50)",
            &[&player],
        )
        .await?;
    for i in 0..2 {
        assert_eq!(
            row.get::<_, Value>(i),
            json!({"status":"fail","data":{"session":"unauthorized"}})
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn deck_projection_version_follows_private_format_grant_revocation() -> TestResult {
    let client = connection().await?;
    let f = super::admission_integrity::fixture(&client, "collection", true, 0).await?;
    let owner = client
        .query_one(
            "SELECT auth_subject FROM app.account WHERE id=$1",
            &[&f.actor],
        )
        .await?
        .get(0);
    client.execute("INSERT INTO app.private_pilot_profile(profile_id, format_id, release_id, hide_format, commander)
        SELECT $1, format_id, $2, true, true FROM app.match WHERE id=$3", &[&f.profile, &f.release, &f.match_id]).await?;
    client
        .execute(
            "INSERT INTO app.commander_pilot_member(release_id,account_id) VALUES($1,$2)",
            &[&f.release, &f.actor],
        )
        .await?;
    let format: Uuid = client
        .query_one(
            "SELECT format_id FROM app.match WHERE id=$1",
            &[&f.match_id],
        )
        .await?
        .get(0);
    let previous = Uuid::from_u128(format.as_u128() - 1);
    let formats = "SELECT (app.read_my_formats($1,1)->'data'->'items') @> jsonb_build_array(jsonb_build_object('id',$2::uuid))";
    super::set_auth_claims(&client, owner).await?;
    assert!(
        client
            .query_one(formats, &[&previous, &format])
            .await?
            .get::<_, bool>(0)
    );
    let stranger = connection().await?;
    let (_, subject) = account(&stranger).await?;
    super::set_auth_claims(&stranger, subject).await?;
    assert!(
        !stranger
            .query_one(formats, &[&previous, &format])
            .await?
            .get::<_, bool>(0)
    );
    let read = "SELECT app.read_my_versioned_projection(true,NULL,10)";
    let visible: Value = client.query_one(read, &[]).await?.get(0);
    let deck: Uuid =
        serde_json::from_value(visible["data"]["projection"]["items"][0]["id"].clone())?;
    let detail = "SELECT app.read_my_deck($1)";
    let own: Value = client.query_one(detail, &[&deck]).await?.get(0);
    assert_eq!(own["data"]["revision"]["id"], json!(f.revision));
    let unavailable = json!({"status":"fail","data":{"deck":"unavailable"}});
    let other: Value = stranger.query_one(detail, &[&deck]).await?.get(0);
    assert_eq!(other, unavailable);
    assert_eq!(
        visible["data"]["projection"]["items"][0]["currentRevisionId"],
        json!(f.revision)
    );

    // Only the grant changes, on another connection. The next validation
    // must reject the old page even though every deck row is unchanged.
    let admin = connection().await?;
    assert_eq!(
        admin
            .execute(
                "DELETE FROM app.commander_pilot_member WHERE release_id=$1 AND account_id=$2",
                &[&f.release, &f.actor]
            )
            .await?,
        1
    );
    assert!(
        !client
            .query_one(formats, &[&previous, &format])
            .await?
            .get::<_, bool>(0)
    );
    let hidden = versions(&client).await?.1;
    assert_ne!(hidden, visible["data"]["version"]);
    let revoked: Value = client.query_one(read, &[]).await?.get(0);
    assert_eq!(revoked["data"]["projection"]["items"], json!([]));
    let denied: Value = client.query_one(detail, &[&deck]).await?.get(0);
    assert_eq!(denied, unavailable);
    admin
        .execute(
            "UPDATE app.private_pilot_profile SET hide_format=false WHERE profile_id=$1",
            &[&f.profile],
        )
        .await?;
    let public: Value = client.query_one(read, &[]).await?.get(0);
    assert_ne!(public["data"]["version"], hidden);
    assert_eq!(public["data"]["projection"], visible["data"]["projection"]);
    admin
        .execute("DELETE FROM auth.sessions WHERE user_id=$1", &[&owner])
        .await?;
    let row = client
        .query_one(
            "SELECT app.read_my_deck($1), app.read_my_deck_library(NULL,10),
                    app.read_my_account(), app.read_my_versioned_projection(true,NULL,10)",
            &[&deck],
        )
        .await?;
    for index in 0..4 {
        assert_eq!(
            row.get::<_, Value>(index)["data"]["session"],
            "unauthorized"
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn deck_projection_version_tracks_dynamic_catalogue_colors_and_art() -> TestResult {
    let client = connection().await?;
    let f = super::admission_integrity::fixture(&client, "collection", true, 0).await?;
    let owner = client
        .query_one(
            "SELECT auth_subject FROM app.account WHERE id=$1",
            &[&f.actor],
        )
        .await?
        .get(0);
    client.execute("UPDATE app.card_set SET code=left(md5(id::text),12) WHERE id=(SELECT set_id FROM app.printing WHERE id=$1)", &[&f.printing]).await?;
    super::set_auth_claims(&client, owner).await?;
    let before = versions(&client).await?;
    client.batch_execute("RESET ROLE").await?;
    client
        .query_one(
            "SELECT app.upsert_dynamic_catalogue_cards(jsonb_build_array(jsonb_build_object(
            'oracleRef',oracle_ref,'name',name,'colorIdentity',jsonb_build_array('G'))),'[]')
         FROM app.card_definition WHERE id=$1",
            &[&f.definition],
        )
        .await?;
    super::set_auth_claims(&client, owner).await?;
    let colors = versions(&client).await?;
    assert_ne!(colors.1, before.1);
    assert_eq!(colors.0, before.0);
    client.batch_execute("RESET ROLE").await?;
    client.query_one(
        "SELECT app.upsert_dynamic_catalogue_cards('[]',jsonb_build_array(jsonb_build_object(
            'externalPrintingRef',p.external_printing_ref,'finish',p.finish,'oracleRef',d.oracle_ref,
            'setCode',s.code,'imageRef','https://example.com/new.jpg','rarity',p.rarity)))
         FROM app.printing p JOIN app.card_definition d ON d.id=p.definition_id
         JOIN app.card_set s ON s.id=p.set_id WHERE p.id=$1", &[&f.printing]).await?;
    super::set_auth_claims(&client, owner).await?;
    let stamped: Value = client
        .query_one("SELECT app.read_my_versioned_projection(true,NULL,10)", &[])
        .await?
        .get(0);
    assert_ne!(stamped["data"]["version"], colors.1);
    let deck = &stamped["data"]["projection"]["items"][0];
    assert_eq!(deck["colorIdentity"], json!(["G"]));
    assert_eq!(deck["faceCard"]["artUrl"], "https://example.com/new.jpg");
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn account_and_deck_reads_use_live_caller_rls_and_exact_available_coins() -> TestResult {
    use spellwake_application::account::{AccountSummary, DeckLibraryPage};
    let client = connection().await?;
    let (owner, session) = subject(&client).await?;
    let defaults = slots(&client).await?;
    let result = command(&client, owner, session, "read_owner", defaults).await?;
    let actor = Uuid::parse_str(result["data"]["accountId"].as_str().unwrap())?;
    client.batch_execute("RESET ROLE").await?;
    let (other, other_session) = subject(&client).await?;
    command(&client, other, other_session, "read_other", defaults).await?;
    client.batch_execute("RESET ROLE").await?;
    super::set_auth_claims(&client, owner).await?;
    let initial = versions(&client).await?;
    client.batch_execute("RESET ROLE").await?;
    let format = Uuid::new_v4();
    client
        .execute(
            "INSERT INTO app.format(id,key,name) VALUES($1,$1::uuid::text,'Owned format')",
            &[&format],
        )
        .await?;
    client
        .query_one(
            "SELECT app.create_deck($1,'Owner deck','collection',$2,$3)",
            &[&actor, &format, &Uuid::new_v4()],
        )
        .await?;
    super::set_auth_claims(&client, owner).await?;
    let after_create = versions(&client).await?;
    assert_ne!(after_create.1, initial.1);
    assert_eq!(after_create.0, initial.0);
    client.batch_execute("RESET ROLE").await?;
    let operation = super::operation(&client, actor).await?;
    let owner_id: Uuid = client
        .query_one(
            "SELECT id FROM app.asset_owner WHERE account_id=$1",
            &[&actor],
        )
        .await?
        .get(0);
    let hold = Uuid::new_v4();
    client.execute("INSERT INTO app.asset_hold(id,owner_id,purpose,commitment_ref,state,operation_id) VALUES($1,$2,'ante',$1::uuid::text,'held',$3)",&[&hold,&owner_id,&operation]).await?;
    client.execute("INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) SELECT $1,i.id,1000 FROM app.inventory_asset i JOIN app.asset_definition d ON d.id=i.asset_definition_id WHERE i.owner_id=$2 AND d.currency_key='coin'",&[&hold,&owner_id]).await?;
    super::set_auth_claims(&client, owner).await?;
    let value: Value = client
        .query_one("SELECT app.read_my_account()", &[])
        .await?
        .get(0);
    let after_hold = versions(&client).await?;
    assert_ne!(after_hold.0, after_create.0);

    let stamped: Value = client
        .query_one("SELECT app.read_my_versioned_projection(false,NULL,1)", &[])
        .await?
        .get(0);
    assert_eq!(stamped["data"]["session"]["accountId"], json!(actor));
    assert_eq!(stamped["data"]["version"], after_hold.0);
    assert_eq!(stamped["data"]["projection"], value["data"]);
    let summary: AccountSummary = serde_json::from_value(value["data"].clone())?;
    summary.validate()?;
    assert_eq!(summary.account_id, actor);
    assert_eq!(summary.wallet.owned.to_string(), "4500");
    assert_eq!(summary.wallet.held.to_string(), "1000");
    assert_eq!(summary.wallet.available.to_string(), "3500");
    client.batch_execute("RESET ROLE").await?;
    client
        .execute(
            "UPDATE app.cosmetic SET display_name='Free account back' WHERE id=$1",
            &[&defaults[0]],
        )
        .await?;
    let paid = Uuid::new_v4();
    client.execute("INSERT INTO app.cosmetic(id,kind,asset_ref,state,display_name) VALUES($1,'dice','test-only:catalogue','active','Catalogue dice')", &[&paid]).await?;
    super::set_auth_claims(&client, owner).await?;
    let mut cursor: Option<Uuid> = None;
    let mut items = Vec::new();
    loop {
        let catalogue: Value = client
            .query_one("SELECT app.read_my_cosmetic_catalogue($1,100)", &[&cursor])
            .await?
            .get(0);
        assert!(!catalogue.to_string().contains("asset_ref"));
        let page: spellwake_application::store::StorePage<
            spellwake_application::store::CosmeticSummary,
        > = serde_json::from_value(catalogue["data"].clone())?;
        page.validate_after(cursor, 100)?;
        items.extend(page.items);
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert!(
        items
            .iter()
            .any(|item| item.id == defaults[0] && item.is_owned && item.is_free)
    );
    assert!(
        items
            .iter()
            .any(|item| item.id == paid && !item.is_owned && !item.is_free)
    );
    let purchases: Value = client
        .query_one("SELECT app.read_my_purchases(NULL,100)", &[])
        .await?
        .get(0);
    assert_eq!(purchases["data"]["items"], json!([]));
    assert!(value["data"].get("authSubject").is_none());
    assert!(
        client
            .query("SELECT auth_subject FROM app.account", &[])
            .await
            .is_err()
    );
    assert!(
        client
            .query("SELECT next_competitive_sequence FROM app.format", &[])
            .await
            .is_err()
    );
    assert_eq!(
        client
            .query_one("SELECT count(*) FROM app.account", &[])
            .await?
            .get::<_, i64>(0),
        1
    );
    let page: Value = client
        .query_one("SELECT app.read_my_deck_library(NULL,1)", &[])
        .await?
        .get(0);
    // Other fixtures may advance the shared catalogue between statements.
    let snapshot = client
        .query_one("SELECT app.read_my_versioned_projection(true,NULL,1), app.read_my_projection_version(true)", &[])
        .await?;
    let stamped: Value = snapshot.get(0);
    assert_eq!(
        stamped["data"]["version"],
        snapshot.get::<_, Value>(1)["data"]["version"]
    );
    assert_eq!(stamped["data"]["projection"], page["data"]);
    let page: DeckLibraryPage = serde_json::from_value(page["data"].clone())?;
    page.validate_after(1, None)?;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name, "Owner deck");
    let next: Value = client
        .query_one(
            "SELECT app.read_my_deck_library($1,1)",
            &[&page.next_cursor],
        )
        .await?
        .get(0);
    assert_eq!(next["data"]["items"], json!([]));
    client.batch_execute("RESET ROLE").await?;
    let replacement = slots(&client).await?;
    client
        .execute(
            "UPDATE app.profile SET default_back_id=$2 WHERE account_id=$1",
            &[&actor, &replacement[0]],
        )
        .await?;
    super::set_auth_claims(&client, owner).await?;
    let changed = versions(&client).await?;
    assert_ne!(changed.0, after_hold.0);
    assert_ne!(changed.1, after_hold.1);
    super::set_auth_claims(&client, other).await?;
    let page: Value = client
        .query_one("SELECT app.read_my_deck_library(NULL,100)", &[])
        .await?
        .get(0);
    assert_eq!(page["data"]["items"], json!([]));
    let original_claims: String = client
        .query_one("SELECT current_setting('request.jwt.claims')", &[])
        .await?
        .get(0);
    client.batch_execute("RESET ROLE").await?;
    client
        .execute("DELETE FROM auth.sessions WHERE id=$1", &[&other_session])
        .await?;
    client.batch_execute("SET ROLE authenticated").await?;
    client
        .query_one(
            "SELECT set_config('request.jwt.claims',$1,false)",
            &[&original_claims],
        )
        .await?;
    let revoked: Value = client
        .query_one("SELECT app.read_my_account()", &[])
        .await?
        .get(0);
    assert_eq!(revoked["status"], "fail");
    for query in [
        "SELECT app.read_my_projection_version(false)",
        "SELECT app.read_my_versioned_projection(true,NULL,10)",
    ] {
        let denied: Value = client.query_one(query, &[]).await?.get(0);
        assert_eq!(denied, revoked);
    }
    client.batch_execute("RESET ROLE").await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn registration_command_preserves_once_only_signup_and_named_username_conflicts() -> TestResult
{
    let client = connection().await?;
    let (owner, session) = subject(&client).await?;
    let defaults = slots(&client).await?;
    let username = format!("api_{}", &owner.simple().to_string()[..16]);
    let created = command(&client, owner, session, &username, defaults).await?;
    assert_eq!(created["status"], "success");
    let actor = Uuid::parse_str(created["data"]["accountId"].as_str().unwrap())?;
    assert_eq!(
        command(&client, owner, session, "different_username", defaults).await?,
        created
    );
    client.batch_execute("RESET ROLE").await?;
    let row=client.query_one("SELECT (SELECT count(*) FROM app.ledger_operation WHERE source_scope='signup' AND actor_account_id=$1),(SELECT sum(i.owned_quantity)::text FROM app.inventory_asset i JOIN app.asset_owner o ON o.id=i.owner_id JOIN app.asset_definition d ON d.id=i.asset_definition_id WHERE o.account_id=$1 AND d.kind='coin'),(SELECT count(*) FROM app.inventory_asset i JOIN app.asset_owner o ON o.id=i.owner_id JOIN app.asset_definition d ON d.id=i.asset_definition_id WHERE o.account_id=$1 AND d.kind IN ('card','pack'))",&[&actor]).await?;
    assert_eq!(row.get::<_, i64>(0), 1);
    assert_eq!(row.get::<_, String>(1), "4500");
    assert_eq!(row.get::<_, i64>(2), 0);
    for name in [username.clone(), username.to_uppercase()] {
        let (other, other_session) = subject(&client).await?;
        assert_eq!(
            command(&client, other, other_session, &name, defaults).await?,
            json!({"status":"fail","data":{"username":"unavailable"}})
        );
        client.batch_execute("RESET ROLE").await?;
        assert_eq!(
            client
                .query_one(
                    "SELECT count(*) FROM app.account WHERE auth_subject=$1",
                    &[&other]
                )
                .await?
                .get::<_, i64>(0),
            0
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn registration_command_classifies_only_known_causes_and_keeps_config_failures_as_errors()
-> TestResult {
    let client = connection().await?;
    let (actor, owner) = account(&client).await?;
    let claims: Value = client
        .query_one("SELECT test_fixture.claims_for_subject($1)", &[&owner])
        .await?
        .get(0);
    let session = Uuid::parse_str(claims["session_id"].as_str().unwrap())?;
    let defaults = slots(&client).await?;
    assert_eq!(
        command(&client, owner, Uuid::new_v4(), "irrelevant", defaults).await?,
        json!({"status":"fail","data":{"session":"unauthorized"}})
    );
    client.batch_execute("RESET ROLE").await?;
    client.execute("UPDATE app.account SET state='deletion_pending',deletion_requested_at=statement_timestamp() WHERE id=$1",&[&actor]).await?;
    assert_eq!(
        command(&client, owner, session, "irrelevant", [Uuid::nil(); 3]).await?,
        json!({"status":"fail","data":{"account":"unavailable"}})
    );
    client.batch_execute("RESET ROLE").await?;
    let (fresh, fresh_session) = subject(&client).await?;
    assert_eq!(
        command(
            &client,
            fresh,
            fresh_session,
            "valid_config_name",
            [Uuid::nil(); 3]
        )
        .await
        .unwrap_err()
        .code(),
        Some(&SqlState::CHECK_VIOLATION)
    );
    // A different23514 must not be mistaken for the known lifecycle check.
    assert_eq!(
        command(&client, fresh, fresh_session, "x", defaults)
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::CHECK_VIOLATION)
    );
    client.batch_execute("RESET ROLE").await?;
    assert_eq!(
        client
            .query_one(
                "SELECT count(*) FROM app.account WHERE auth_subject=$1",
                &[&fresh]
            )
            .await?
            .get::<_, i64>(0),
        0
    );
    for role in ["anon", "authenticated", "supabase_auth_admin"] {
        client.batch_execute(&format!("SET ROLE {role}")).await?;
        assert!(
            client
                .query_one(
                    "SELECT app.register_account_command($1,$2,'forbidden',$3,$3,$3)",
                    &[&fresh, &fresh_session, &Uuid::nil()]
                )
                .await
                .is_err()
        );
        client.batch_execute("RESET ROLE").await?;
    }
    Ok(())
}
