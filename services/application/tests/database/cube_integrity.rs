//! Live PostgreSQL integration tests for Phase 2: First-Class Cubes
//! (`app.cube`, `app.cube_revision`, `app.cube_entry`, `app.cube_custom_entry`,
//! owner-only RLS, Commander Cube defaults, 180-card playable flag, custom-card
//! open-only isolation, and retirement PII minimization).
use super::{TestResult, account, connection, set_auth_claims};
use serde_json::{Value, json};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn cube_crud_rls_commander_defaults_custom_isolation_and_retirement_minimization()
-> TestResult {
    let c = connection().await?;
    let (owner_id, owner_sub) = account(&c).await?;
    let (_, stranger_sub) = account(&c).await?;

    // Seed a card_definition for entries.
    let def_id: Uuid = c
        .query_one("SELECT id FROM app.card_definition LIMIT 1", &[])
        .await?
        .get(0);

    // Owner creates an Open Play Commander Cube.
    set_auth_claims(&c, owner_sub).await?;
    let created: Value = c
        .query_one(
            "SELECT app.create_cube('open', 'Aaron Commander Cube', '2-pick 20-card packs', true)",
            &[],
        )
        .await?
        .get(0);
    assert_eq!(created["status"], "success", "{created}");
    let cube_id = Uuid::parse_str(created["data"]["cubeId"].as_str().unwrap())?;

    // Save a 90-card WIP revision with tags and showcase card -> playable=false (<180).
    let wip_entries = json!([
        { "definitionId": def_id, "quantity": 90, "tags": ["Commander", "Land"] }
    ]);
    let saved_wip: Value = c
        .query_one(
            "SELECT app.save_cube_revision($1, $2, '[]'::jsonb, '{\"collationSlots\": null}'::jsonb, $3, NULL, NULL, NULL)",
            &[&cube_id, &wip_entries, &def_id],
        )
        .await?
        .get(0);
    assert_eq!(saved_wip["status"], "success", "{saved_wip}");
    assert_eq!(saved_wip["data"]["cardCount"].as_i64(), Some(90));
    assert_eq!(saved_wip["data"]["playable"].as_bool(), Some(false));

    // Malformed tags: null and duplicate entries return clean fail JSON instead of crashing.
    let dup_entries = json!([
        { "definitionId": def_id, "quantity": 1, "tags": null },
        { "definitionId": def_id, "quantity": 1, "tags": [] }
    ]);
    let dup_res: Value = c
        .query_one(
            "SELECT app.save_cube_revision($1, $2, '[]'::jsonb, NULL, NULL, NULL, NULL, NULL)",
            &[&cube_id, &dup_entries],
        )
        .await?
        .get(0);
    assert_eq!(dup_res["status"], "fail", "{dup_res}");

    // Read own cubes: Commander Cube defaults (20-card packs, 40 life, 60 min deck) preserved.
    let my_cubes: Value = c
        .query_one("SELECT app.read_my_cubes('open')", &[])
        .await?
        .get(0);
    assert_eq!(my_cubes["status"], "success", "{my_cubes}");
    let cube_view = &my_cubes["data"]["cubes"][0];
    assert_eq!(cube_view["isCommanderCube"].as_bool(), Some(true));
    assert_eq!(cube_view["defaultPackSize"].as_i64(), Some(20));

    // Collection Cube rejects custom entries cleanly.
    let col_created: Value = c
        .query_one(
            "SELECT app.create_cube('collection', 'Paper Vintage Cube', NULL, false)",
            &[],
        )
        .await?
        .get(0);
    let col_cube_id = Uuid::parse_str(col_created["data"]["cubeId"].as_str().unwrap())?;
    let bad_custom = json!([{ "customCardRevisionId": Uuid::new_v4(), "quantity": 1, "tags": [] }]);
    let rejected: Value = c
        .query_one(
            "SELECT app.save_cube_revision($1, '[]'::jsonb, $2, NULL, NULL, NULL, NULL, NULL)",
            &[&col_cube_id, &bad_custom],
        )
        .await?
        .get(0);
    assert_eq!(rejected["status"], "fail", "{rejected}");
    c.batch_execute("RESET ROLE").await?;

    // Stranger cannot read owner's cube via RLS.
    set_auth_claims(&c, stranger_sub).await?;
    let stranger_seen: i64 = c
        .query_one("SELECT count(*) FROM app.cube WHERE id=$1", &[&cube_id])
        .await?
        .get(0);
    assert_eq!(stranger_seen, 0);
    c.batch_execute("RESET ROLE").await?;

    // Retirement PII minimization scrubs name and description.
    let minimized: i32 = c
        .query_one("SELECT app.minimize_retired_cubes($1)", &[&owner_id])
        .await?
        .get(0);
    assert!(minimized >= 2);
    let row = c
        .query_one(
            "SELECT name, description FROM app.cube WHERE id=$1",
            &[&cube_id],
        )
        .await?;
    let (min_name, min_desc): (String, Option<String>) = (row.get(0), row.get(1));
    assert_eq!(min_name, "Retired Cube");
    assert!(min_desc.is_none());
    Ok(())
}
