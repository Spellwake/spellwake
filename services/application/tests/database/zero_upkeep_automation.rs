//! Live PostgreSQL integration tests for Zero-Upkeep Automation RPCs,
//! RLS enforcement, AI hidden `system_pool` legality pruning, calendar
//! materialization, and v6 5-slot (`2 Premier + 2 Supplemental + 1 Deep-Cut`)
//! clamped proportional approval supply ballots + automatic Crucible drops.
use super::{TestResult, account, connection, game_scope, pricing, set_auth_claims};
use serde_json::{Value, json};
use tokio_postgres::error::SqlState;
use uuid::Uuid;

const HASH: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn automation_sync_leases_single_flight_failure_counters_and_alert_dedup() -> TestResult {
    let c = connection().await?;
    let (_, subject) = account(&c).await?;

    // Unprivileged roles cannot execute internal sync RPCs or read sync/alert tables.
    for role in ["anon", "authenticated"] {
        c.batch_execute(&format!("SET ROLE {role}")).await?;
        assert_eq!(
            c.query_one(
                "SELECT app.acquire_automation_sync_lease('scryfall_catalog','probe',60)",
                &[],
            )
            .await
            .unwrap_err()
            .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        assert_eq!(
            c.query_one(
                "SELECT app.record_automation_alert('fp:1','ops','warning','t','{}'::jsonb,NULL,NULL)",
                &[],
            )
            .await
            .unwrap_err()
            .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        assert_eq!(
            c.query("SELECT domain FROM app.automation_sync_state", &[])
                .await
                .unwrap_err()
                .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        assert_eq!(
            c.query("SELECT fingerprint FROM app.automation_alert_log", &[])
                .await
                .unwrap_err()
                .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        c.batch_execute("RESET ROLE").await?;
    }

    // Service role acquires single-flight lease cleanly.
    c.batch_execute("SET ROLE service_role").await?;
    let domain = "scryfall_catalog";
    assert!(
        c.query_one(
            "SELECT app.acquire_automation_sync_lease($1,'worker-a',300)",
            &[&domain],
        )
        .await?
        .get::<_, bool>(0)
    );
    // Competing worker cannot take an active lease.
    assert!(
        !c.query_one(
            "SELECT app.acquire_automation_sync_lease($1,'worker-b',300)",
            &[&domain],
        )
        .await?
        .get::<_, bool>(0)
    );

    // First failure increments consecutive_failures to 1 and releases lease.
    let fail_1: i32 = c
        .query_one(
            "SELECT app.finish_automation_sync_lease($1,'worker-a',false,NULL,NULL,'upstream 503')",
            &[&domain],
        )
        .await?
        .get(0);
    assert_eq!(fail_1, 1);

    // Second worker can now acquire, and a second consecutive failure reaches alert threshold (2).
    assert!(
        c.query_one(
            "SELECT app.acquire_automation_sync_lease($1,'worker-b',300)",
            &[&domain],
        )
        .await?
        .get::<_, bool>(0)
    );
    let fail_2: i32 = c
        .query_one(
            "SELECT app.finish_automation_sync_lease($1,'worker-b',false,NULL,NULL,'upstream timeout')",
            &[&domain],
        )
        .await?
        .get(0);
    assert_eq!(fail_2, 2);

    // Success resets consecutive_failures back to 0 and records ETag.
    assert!(
        c.query_one(
            "SELECT app.acquire_automation_sync_lease($1,'worker-c',300)",
            &[&domain],
        )
        .await?
        .get::<_, bool>(0)
    );
    let reset: i32 = c
        .query_one(
            "SELECT app.finish_automation_sync_lease($1,'worker-c',true,'etag-v42','2026-11-29T12:00:00Z',NULL)",
            &[&domain],
        )
        .await?
        .get(0);
    assert_eq!(reset, 0);

    // Alert log deduplicates identical fingerprints.
    let fp = format!("ops-sync-failure:{}", Uuid::new_v4());
    let first_alert: bool = c
        .query_one(
            "SELECT app.record_automation_alert($1,'ops_sync_failure','critical','Scryfall sync failed',$2,42,'resend_abc')",
            &[&fp, &json!({"domain": domain, "failures": 2})],
        )
        .await?
        .get(0);
    assert!(first_alert);
    let duplicate_alert: bool = c
        .query_one(
            "SELECT app.record_automation_alert($1,'ops_sync_failure','critical','Scryfall sync failed',$2,42,'resend_abc')",
            &[&fp, &json!({"domain": domain, "failures": 3})],
        )
        .await?
        .get(0);
    assert!(!duplicate_alert);
    c.batch_execute("RESET ROLE").await?;

    // Sanity check authenticated session still cannot inspect automation_sync_state.
    set_auth_claims(&c, subject).await?;
    assert!(
        c.query("SELECT domain FROM app.automation_sync_state", &[])
            .await
            .is_err()
    );
    c.batch_execute("RESET ROLE").await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn card_sets_release_schedules_and_calendar_horizon_materialize_cleanly() -> TestResult {
    let c = connection().await?;
    let (_, subject) = account(&c).await?;
    let ext_ref = format!("test-set-{}", Uuid::new_v4());
    let set_id: Uuid = c
        .query_one(
            "INSERT INTO app.card_set(external_set_ref,name) VALUES($1,'Test Horizon Set') RETURNING id",
            &[&ext_ref],
        )
        .await?
        .get(0);

    c.batch_execute("SET ROLE service_role").await?;
    let updated: i32 = c
        .query_one(
            "SELECT app.upsert_card_sets_metadata($1)",
            &[&json!([
                {
                    "externalSetRef": ext_ref,
                    "code": "ZUP",
                    "setType": "expansion",
                    "releasedAt": "2026-12-18",
                    "keyArtUrl": "https://cards.scryfall.io/art_crop/front/a/b/abcd.jpg",
                    "iconSvgUrl": "https://svgs.scryfall.io/sets/zup.svg"
                }
            ])],
        )
        .await?
        .get(0);
    assert_eq!(updated, 1);

    // Upsert an automated release schedule with a >120-char set name whose Pre-Prerelease Thursday
    // falls 3 days from today so `materialize_collection_calendar_horizon(14)` materializes all 3 prerelease kinds.
    let long_name = format!("Universes Beyond: {} Chronicle", "A".repeat(140));
    let release_date: String = c
        .query_one(
            "SELECT (((clock_timestamp() AT TIME ZONE 'UTC')::date + 11))::text",
            &[],
        )
        .await?
        .get(0);
    let expected_pre: String = c
        .query_one(
            "SELECT (((clock_timestamp() AT TIME ZONE 'UTC')::date + 3))::text",
            &[],
        )
        .await?
        .get(0);
    let set_code = format!(
        "Z{}",
        Uuid::new_v4().simple().to_string()[..5].to_uppercase()
    );
    let upserted: i32 = c
        .query_one(
            "SELECT app.upsert_automated_release_schedules($1)",
            &[&json!([
                {
                    "setCode": set_code,
                    "setName": long_name,
                    "setType": "expansion",
                    "globalReleaseDate": release_date,
                    "supplyTier": "standard_premier",
                    "relativeSupplyRatioBps": 10000,
                    "spoiledCardCount": 260,
                    "expectedSetSize": 270,
                    "hasVerifiedCollationSheets": true,
                    "phase": "pre_prerelease_live"
                }
            ])],
        )
        .await?
        .get(0);
    assert_eq!(upserted, 1);
    c.batch_execute("RESET ROLE").await?;

    // Verify metadata persisted and `pre_prerelease_at` generated column equals `global_release_date - 8 days 00:00 UTC`.
    let set_row = c
        .query_one(
            "SELECT code,set_type,key_art_url,icon_svg_url FROM app.card_set WHERE id=$1",
            &[&set_id],
        )
        .await?;
    assert_eq!(set_row.get::<_, Option<String>>(0).as_deref(), Some("ZUP"));
    assert_eq!(
        set_row.get::<_, Option<String>>(1).as_deref(),
        Some("expansion")
    );
    assert!(
        set_row
            .get::<_, Option<String>>(2)
            .unwrap()
            .starts_with("https://")
    );
    let pre_day: String = c
        .query_one(
            "SELECT to_char(pre_prerelease_at AT TIME ZONE 'UTC','YYYY-MM-DD') FROM app.automated_release_schedule WHERE set_code=$1",
            &[&set_code],
        )
        .await?
        .get(0);
    assert_eq!(pre_day, expected_pre);

    // Materialize 14-day calendar horizon (verifying >120-char set name truncates cleanly and Sealed/Draft/2HG prereleases emit).
    let materialized: i32 = c
        .query_one(
            "SELECT app.materialize_collection_calendar_horizon(14)",
            &[],
        )
        .await?
        .get(0);
    assert!(
        materialized >= 3,
        "expected at least 3 prerelease occurrences, got {materialized}"
    );

    let prerelease_kinds: Vec<String> = c
        .query(
            "SELECT DISTINCT event_kind FROM app.collection_scheduled_occurrence WHERE set_code=$1 ORDER BY event_kind",
            &[&set_code],
        )
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        prerelease_kinds,
        vec![
            "quarterly_prerelease_draft".to_owned(),
            "quarterly_prerelease_sealed".to_owned(),
            "quarterly_prerelease_two_headed_giant".to_owned(),
        ]
    );

    // Authenticated reader can query `read_collection_event_calendar`; anon is denied.
    c.batch_execute("SET ROLE anon").await?;
    assert_eq!(
        c.query_one("SELECT app.read_collection_event_calendar(NULL,NULL)", &[])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::INSUFFICIENT_PRIVILEGE)
    );
    c.batch_execute("RESET ROLE").await?;
    set_auth_claims(&c, subject).await?;
    let cal: Value = c
        .query_one("SELECT app.read_collection_event_calendar(NULL,NULL)", &[])
        .await?
        .get(0);
    assert_eq!(cal["status"], "success", "{cal}");
    assert!(cal["data"]["occurrences"].as_array().unwrap().len() >= 3);
    c.batch_execute("RESET ROLE").await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn commander_brackets_and_canlander_manifests_publish_and_read_authenticated() -> TestResult {
    let c = connection().await?;
    let (_, subject) = account(&c).await?;

    let digest_v1 = format!(
        "sha256:{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let digest_v2 = format!(
        "sha256:{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let combos = json!([{"cards": ["Thassa's Oracle", "Demonic Consultation"], "earlyGame": true}]);

    c.batch_execute("SET ROLE service_role").await?;
    let id1: Uuid = c
        .query_one(
            "SELECT app.publish_commander_bracket_manifest($1,$2,$3,$4,$5,$6,clock_timestamp(),clock_timestamp())",
            &[
                &digest_v1,
                &vec!["Armageddon".to_owned()],
                &vec!["Time Warp".to_owned()],
                &vec!["Demonic Tutor".to_owned()],
                &combos,
                &40_i32,
            ],
        )
        .await?
        .get(0);
    // Re-publishing same digest is idempotent.
    let id1_replay: Uuid = c
        .query_one(
            "SELECT app.publish_commander_bracket_manifest($1,$2,$3,$4,$5,$6,clock_timestamp(),clock_timestamp())",
            &[
                &digest_v1,
                &vec!["Armageddon".to_owned()],
                &vec!["Time Warp".to_owned()],
                &vec!["Demonic Tutor".to_owned()],
                &combos,
                &40_i32,
            ],
        )
        .await?
        .get(0);
    assert_eq!(id1, id1_replay);

    let id2: Uuid = c
        .query_one(
            "SELECT app.publish_commander_bracket_manifest($1,$2,$3,$4,$5,$6,clock_timestamp(),clock_timestamp())",
            &[
                &digest_v2,
                &vec!["Armageddon".to_owned(), "Ravages of War".to_owned()],
                &vec!["Time Warp".to_owned()],
                &vec!["Demonic Tutor".to_owned(), "Vampiric Tutor".to_owned()],
                &combos,
                &45_i32,
            ],
        )
        .await?
        .get(0);
    assert_ne!(id1, id2);

    // Record CanLander sync run with a populated legality revision and pointed card.
    c.batch_execute("RESET ROLE").await?;
    let cl_fmt: Uuid = c
        .query_one(
            "INSERT INTO app.format(key,name) VALUES('canadian-highlander','Canadian Highlander') ON CONFLICT (key) DO UPDATE SET name=EXCLUDED.name RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let cl_legality: Uuid = c
        .query_one(
            "INSERT INTO app.legality_revision(source_ref,effective_at,imported_at) VALUES('fixture:canlander-read',clock_timestamp(),clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let sol_def: Uuid = c
        .query_one(
            "INSERT INTO app.card_definition(oracle_ref,name) VALUES($1,'Sol Ring') RETURNING id",
            &[&Uuid::new_v4().to_string()],
        )
        .await?
        .get(0);
    c.execute(
        "INSERT INTO app.format_card_points(format_id,legality_revision_id,definition_id,points) VALUES($1,$2,$3,4)",
        &[&cl_fmt, &cl_legality, &sol_def],
    )
    .await?;
    c.batch_execute("SET ROLE service_role").await?;
    let canlander_digest = format!(
        "sha256:{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let run_id: Uuid = c
        .query_one(
            "SELECT app.record_canlander_sync_run('https://canadianhighlander.ca/points-list/',$1,25,'published',$2)",
            &[&canlander_digest, &cl_legality],
        )
        .await?
        .get(0);
    assert_ne!(run_id, Uuid::nil());
    c.batch_execute("RESET ROLE").await?;

    // Authenticated session reads latest Commander Bracket manifest (v2) and CanLander points cleanly.
    set_auth_claims(&c, subject).await?;
    let bracket_resp: Value = c
        .query_one("SELECT app.read_active_commander_bracket_manifest()", &[])
        .await?
        .get(0);
    assert_eq!(bracket_resp["status"], "success", "{bracket_resp}");
    assert_eq!(bracket_resp["data"]["manifest"]["sourceDigest"], digest_v2);
    assert_eq!(bracket_resp["data"]["manifest"]["gameChangerCount"], 45);
    assert_eq!(
        bracket_resp["data"]["manifest"]["mldCardNames"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        bracket_resp["data"]["manifest"]["permanentFastManaCardNames"]
            .as_array()
            .unwrap()
            .len(),
        12
    );

    let canlander_resp: Value = c
        .query_one("SELECT app.read_active_canlander_points()", &[])
        .await?
        .get(0);
    assert_eq!(canlander_resp["status"], "success", "{canlander_resp}");
    assert_eq!(
        canlander_resp["data"]["manifest"]["contentDigest"],
        canlander_digest
    );
    let cl_entries = canlander_resp["data"]["manifest"]["entries"]
        .as_array()
        .unwrap();
    assert!(
        cl_entries
            .iter()
            .any(|e| e["cardName"] == "Sol Ring" && e["points"] == 4),
        "expected Sol Ring = 4 in {cl_entries:?}"
    );

    // Anon is denied both read RPCs.
    c.batch_execute("RESET ROLE; SET ROLE anon").await?;
    for fn_call in [
        "SELECT app.read_active_commander_bracket_manifest()",
        "SELECT app.read_active_canlander_points()",
    ] {
        assert_eq!(
            c.query_one(fn_call, &[]).await.unwrap_err().code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
    }
    c.batch_execute("RESET ROLE").await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn ai_system_pool_enforces_hidden_rls_and_prunes_illegal_and_overpointed_decks() -> TestResult
{
    let c = connection().await?;
    let (_, subject) = account(&c).await?;

    // Hidden `ai_system_pool_entry` denies direct access to anon and authenticated.
    for role in ["anon", "authenticated"] {
        c.batch_execute(&format!("SET ROLE {role}")).await?;
        assert_eq!(
            c.query("SELECT deck_id FROM app.ai_system_pool_entry", &[])
                .await
                .unwrap_err()
                .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        c.batch_execute("RESET ROLE").await?;
    }
    set_auth_claims(&c, subject).await?;
    assert_eq!(
        c.query("SELECT deck_id FROM app.ai_system_pool_entry", &[])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::INSUFFICIENT_PRIVILEGE)
    );
    c.batch_execute("RESET ROLE").await?;

    // Reproduce the unrelated committed bot from the unified event suite.
    // Its UUID may sort before, between or after the five decks below.
    let unrelated_format: Uuid = c
        .query_one(
            "INSERT INTO app.format(key,name) VALUES($1,'Unrelated event') RETURNING id",
            &[&format!("ev-fmt-{}", Uuid::new_v4().simple())],
        )
        .await?
        .get(0);
    super::event_lifecycle_integrity::seed_event_pool(&c, unrelated_format).await?;

    // Seed formats, cosmetics, set, cards, legality revisions, and 5 system_pool decks.
    let std_fmt: Uuid = c
        .query_one(
            "INSERT INTO app.format(key,name) VALUES('standard','Standard') ON CONFLICT (key) DO UPDATE SET name=EXCLUDED.name RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let vintage_fmt: Uuid = c
        .query_one(
            "INSERT INTO app.format(key,name) VALUES('vintage','Vintage') ON CONFLICT (key) DO UPDATE SET name=EXCLUDED.name RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let canlander_fmt: Uuid = c
        .query_one(
            "INSERT INTO app.format(key,name) VALUES('canadian-highlander','Canadian Highlander') ON CONFLICT (key) DO UPDATE SET name=EXCLUDED.name RETURNING id",
            &[],
        )
        .await?
        .get(0);

    let mut cosmetics = Vec::with_capacity(3);
    for kind in ["back", "sleeve", "dice"] {
        let id: Uuid = c
            .query_one(
                "INSERT INTO app.cosmetic(kind,asset_ref,state,is_free) VALUES($1,'fixture:pool','active',true) RETURNING id",
                &[&kind],
            )
            .await?
            .get(0);
        cosmetics.push(id);
    }
    let set_id: Uuid = c
        .query_one(
            "INSERT INTO app.card_set(external_set_ref,name) VALUES($1,'Pool Set') RETURNING id",
            &[&Uuid::new_v4().to_string()],
        )
        .await?
        .get(0);

    let mut defs = Vec::with_capacity(4);
    let mut printings = Vec::with_capacity(4);
    for label in ["LegalCard", "BannedCard", "RestrictedCard", "PointedLotus"] {
        let def: Uuid = c
            .query_one(
                "INSERT INTO app.card_definition(oracle_ref,name) VALUES($1,$2) RETURNING id",
                &[&Uuid::new_v4().to_string(), &label],
            )
            .await?
            .get(0);
        let pr: Uuid = c
            .query_one(
                "INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,image_ref) VALUES($1,$2,$3,'rare','nonfoil','fixture') RETURNING id",
                &[&def, &set_id, &Uuid::new_v4().to_string()],
            )
            .await?
            .get(0);
        defs.push(def);
        printings.push(pr);
    }
    let (legal_def, banned_def, restricted_def, pointed_def) = (defs[0], defs[1], defs[2], defs[3]);
    let (legal_pr, banned_pr, restricted_pr, pointed_pr) =
        (printings[0], printings[1], printings[2], printings[3]);

    let rev_std: Uuid = c
        .query_one(
            "INSERT INTO app.legality_revision(source_ref,effective_at,imported_at) VALUES('fixture:std-rev',clock_timestamp(),clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let rev_empty: Uuid = c
        .query_one(
            "INSERT INTO app.legality_revision(source_ref,effective_at,imported_at) VALUES('fixture:empty-rev',clock_timestamp(),clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    c.execute(
        "INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status) VALUES($1,$4,$5,'legal'),($2,$4,$5,'banned'),($3,$4,$5,'restricted')",
        &[&legal_def, &banned_def, &restricted_def, &std_fmt, &rev_std],
    )
    .await?;

    let rev_cl: Uuid = c
        .query_one(
            "INSERT INTO app.legality_revision(source_ref,effective_at,imported_at) VALUES('fixture:cl-rev',clock_timestamp(),clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    // Canadian Highlander evaluates base legality against Vintage + 10-point budget.
    c.execute(
        "INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status) VALUES($1,$3,$4,'legal'),($2,$3,$4,'legal')",
        &[&legal_def, &pointed_def, &vintage_fmt, &rev_cl],
    )
    .await?;
    c.execute(
        "INSERT INTO app.format_card_points(format_id,legality_revision_id,definition_id,points) VALUES($1,$2,$3,6)",
        &[&canlander_fmt, &rev_cl, &pointed_def],
    )
    .await?;

    // Seed system_pool decks & ai_system_pool_entry rows.
    type PoolDeckSpec<'a> = (&'a str, &'a str, Uuid, Uuid, Vec<(Uuid, Uuid, i64)>);
    let specs: &[PoolDeckSpec<'_>] = &[
        (
            "std_legal",
            "standard",
            std_fmt,
            rev_std,
            vec![(legal_def, legal_pr, 4), (restricted_def, restricted_pr, 1)],
        ),
        (
            "cl_legal_6pt",
            "canadian-highlander",
            canlander_fmt,
            rev_cl,
            vec![(legal_def, legal_pr, 1), (pointed_def, pointed_pr, 1)],
        ),
        (
            "std_banned",
            "standard",
            std_fmt,
            rev_std,
            vec![(legal_def, legal_pr, 4), (banned_def, banned_pr, 1)],
        ),
        (
            "std_over_restricted",
            "standard",
            std_fmt,
            rev_std,
            vec![(restricted_def, restricted_pr, 2)],
        ),
        (
            "cl_over_12pt",
            "canadian-highlander",
            canlander_fmt,
            rev_cl,
            vec![(pointed_def, pointed_pr, 2)],
        ),
    ];
    // The first two fixture decks are legal again after Stage 2 is re-enabled.
    // Other formats may occupy intervening pages.
    let mut ids: Vec<_> = specs.iter().map(|_| Uuid::new_v4()).collect();
    ids.sort_unstable();
    for ((name, fmt_key, fmt_id, seed_rev, cards), &deck_id) in specs.iter().zip(&ids) {
        let deck_rev = Uuid::new_v4();
        c.batch_execute("BEGIN").await?;
        c.execute(
            "INSERT INTO app.deck(id,source_kind,system_pool_ref,source_manifest_ref,mode,format_id,name,back_id,sleeve_id,dice_id) VALUES($1,'system_pool','pool:'||$1::uuid::text,'manifest:'||$1::uuid::text,'collection',$2,$3,$4,$5,$6)",
            &[&deck_id, fmt_id, name, &cosmetics[0], &cosmetics[1], &cosmetics[2]],
        )
        .await?;
        c.execute(
            "INSERT INTO app.deck_revision(id,deck_id,revision_number,created_at) VALUES($1,$2,1,clock_timestamp())",
            &[&deck_rev, &deck_id],
        )
        .await?;
        for (def_id, pr_id, qty) in cards {
            c.execute(
                "INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity) VALUES($1,$2,$3,'main',$4::bigint)",
                &[&deck_rev, def_id, pr_id, qty],
            )
            .await?;
        }
        c.execute(
            "UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=$1",
            &[&deck_rev],
        )
        .await?;
        c.execute(
            "UPDATE app.deck SET current_revision_id=$1 WHERE id=$2",
            &[&deck_rev, &deck_id],
        )
        .await?;
        c.execute(
            "INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,stage2_verified,active,legality_revision_id) VALUES($1,$2,'mtgjson_precon',$3,'competitive',true,true,$4)",
            &[&deck_id, fmt_key, &format!("src:{name}:{deck_id}"), seed_rev],
        )
        .await?;
        c.batch_execute("COMMIT").await?;
    }

    c.batch_execute("SET ROLE service_role").await?;
    // Empty legality revision must refuse to prune and return 0 without deactivating legal decks.
    let pruned_empty: i32 = c
        .query_one(
            "SELECT app.prune_illegal_ai_system_pool_decks($1,$2)",
            &[&std_fmt, &rev_empty],
        )
        .await?
        .get(0);
    assert_eq!(pruned_empty, 0);

    let pruned_std: i32 = c
        .query_one(
            "SELECT app.prune_illegal_ai_system_pool_decks($1,$2)",
            &[&std_fmt, &rev_std],
        )
        .await?
        .get(0);
    assert_eq!(
        pruned_std, 2,
        "must prune std_banned and std_over_restricted"
    );

    let pruned_cl: i32 = c
        .query_one(
            "SELECT app.prune_illegal_ai_system_pool_decks($1,$2)",
            &[&canlander_fmt, &rev_cl],
        )
        .await?
        .get(0);
    assert_eq!(pruned_cl, 1, "must prune cl_over_12pt (2x 6pt > 10)");
    c.batch_execute("RESET ROLE").await?;

    for (((name, ..), deck_id), expected) in specs
        .iter()
        .zip(&ids)
        .zip([true, true, false, false, false])
    {
        let actual: bool = c
            .query_one(
                "SELECT active FROM app.ai_system_pool_entry WHERE deck_id=$1",
                &[deck_id],
            )
            .await?
            .get(0);
        assert_eq!(actual, expected, "unexpected active state for {name}");
    }
    bounded_pool_publication(&c, &ids, &defs, rev_cl, std_fmt).await
}

const RECONCILE_PAGE: &str = "SELECT app.reconcile_ai_system_pool_legality_page(NULL,$1,$2)";

/// Check every full page against the global keyset. A final short (possibly
/// empty) page is required to mark the durable checkpoint complete.
async fn assert_pool_pages(
    c: &tokio_postgres::Client,
    mut after: Option<Uuid>,
    expected: &[Uuid],
    limit: i32,
    finish: bool,
) -> TestResult {
    let pages = expected.chunks_exact(usize::try_from(limit)?);
    assert!(finish || pages.remainder().is_empty());
    for batch in pages {
        let part: Value = c.query_one(RECONCILE_PAGE, &[&after, &limit]).await?.get(0);
        after = batch.last().copied();
        assert_eq!(part.get("nextCursor"), Some(&json!(after)));
    }
    if finish {
        let done: Value = c.query_one(RECONCILE_PAGE, &[&after, &limit]).await?.get(0);
        assert_eq!(done, json!({"nextCursor":null}));
    }
    Ok(())
}

async fn assert_pool_skipped(c: &tokio_postgres::Client) -> TestResult {
    let result: Value = c
        .query_one(RECONCILE_PAGE, &[&None::<Uuid>, &32_i32])
        .await?
        .get(0);
    assert_eq!(result, json!({"nextCursor":null,"skipped":true}));
    Ok(())
}

async fn bounded_pool_publication(
    c: &tokio_postgres::Client,
    ids: &[Uuid],
    defs: &[Uuid],
    rev_cl: Uuid,
    std_fmt: Uuid,
) -> TestResult {
    let peer = connection().await?;
    let digest = format!(
        "sha256:{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let commander = "SELECT app.publish_commander_bracket_manifest($1,'{}','{}','{}','[]',0,clock_timestamp(),clock_timestamp())";
    c.query_one(commander, &[&digest]).await?;
    c.execute("INSERT INTO app.canlander_points_sync_run(source_url,content_digest,entry_count,status,legality_revision_id)
        VALUES('fixture:bounded',$1,20,'published',$2)",&[&digest,&rev_cl]).await?;
    c.execute(
        "UPDATE app.card_definition SET stage2_playable=false WHERE id=ANY($1)",
        &[&defs],
    )
    .await?;
    // The production cursor walks all formats, including decks retained for
    // re-evaluation. Only the status assertions below are fixture-scoped.
    let mut order: Vec<Uuid> = peer
        .query_one(
            "SELECT array_agg(deck_id ORDER BY deck_id) FROM app.ai_system_pool_entry
         WHERE active OR (legality_revision_id IS NOT NULL AND deactivation_reason
            IN ('stage2_card_disabled','legality_revision_pruned'))",
            &[],
        )
        .await?
        .get(0);
    assert!(order.len() > ids.len());
    let first = order.binary_search(&ids[0]).unwrap();
    let second = order.binary_search(&ids[1]).unwrap();
    let predecessor = order[second - 1];
    let active = "SELECT coalesce(array_agg(deck_id ORDER BY deck_id),'{}'::uuid[]) FROM app.ai_system_pool_entry WHERE active AND deck_id=ANY($1)";
    let checkpoint = "SELECT last_deck FROM app.ai_pool_reconcile_checkpoint";
    c.batch_execute("SET statement_timeout='2s'; SET ROLE service_role")
        .await?;

    // A lock on the second fixture deck cannot block any earlier page.
    peer.batch_execute("BEGIN").await?;
    peer.query_one(
        "SELECT deck_id FROM app.ai_system_pool_entry WHERE deck_id=$1 FOR UPDATE",
        &[&ids[1]],
    )
    .await?;
    assert_pool_pages(c, None, &order[..second], 1, false).await?;
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        ids[1..2]
    );
    assert_eq!(
        c.query_one(RECONCILE_PAGE, &[&predecessor, &1_i32])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::LOCK_NOT_AVAILABLE)
    );
    peer.batch_execute("ROLLBACK").await?;
    assert_eq!(
        peer.query_one(checkpoint, &[]).await?.get::<_, Uuid>(0),
        predecessor
    );
    assert_eq!(
        peer.query_one("SELECT count(*) FROM app.ai_pool_reconcile_stage", &[])
            .await?
            .get::<_, i64>(0),
        0
    );

    // An unchanged audit row, ON CONFLICT DO NOTHING, an empty write and a
    // no-op update must all preserve the committed rule generation.
    let pinned = "SELECT app.ai_pool_rule_version(NULL)";
    let version: Value = peer.query_one(pinned, &[]).await?.get(0);
    let audit: Value = c
        .query_one(
            "SELECT app.publish_canlander_points_manifest('fixture:bounded',$1,$2)",
            &[
                &digest,
                &json!(vec![json!({"cardName":"PointedLotus","points":6}); 20]),
            ],
        )
        .await?
        .get(0);
    assert_eq!(audit["status"], "unchanged");
    c.query_one(commander, &[&digest]).await?;
    peer.execute(
        "UPDATE app.card_definition SET stage2_playable=stage2_playable WHERE id=ANY($1)",
        &[&defs],
    )
    .await?;
    peer.batch_execute("DELETE FROM app.card_legality WHERE false")
        .await?;
    assert_eq!(
        peer.query_one(pinned, &[]).await?.get::<_, Value>(0),
        version
    );
    // Lose the client cursor. The server resumes after the committed page.
    assert_pool_pages(c, None, &ids[1..2], 1, false).await?;
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        Vec::<Uuid>::new()
    );

    // Both previously legal decks are now inactive. A new generation must
    // reconsider them without a manual pool edit, including before the cursor.
    assert_eq!(
        peer.query_one(
            "SELECT count(*) FROM app.ai_system_pool_entry
        WHERE deck_id=ANY($1) AND NOT active AND NOT stage2_verified
          AND deactivation_reason='stage2_card_disabled'",
            &[&&ids[..2]]
        )
        .await?
        .get::<_, i64>(0),
        2
    );
    peer.execute(
        "UPDATE app.card_definition SET stage2_playable=true WHERE id=ANY($1)",
        &[&defs],
    )
    .await?;
    assert_eq!(
        c.query_one(RECONCILE_PAGE, &[&ids[1], &1_i32])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::T_R_SERIALIZATION_FAILURE)
    );
    assert_pool_pages(c, None, &order[..=first], 1, false).await?;
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        ids[..1]
    );
    assert_pool_pages(c, Some(ids[0]), &order[first + 1..], 1, true).await?;
    assert_eq!(
        peer.query_one(checkpoint, &[])
            .await?
            .get::<_, Option<Uuid>>(0),
        None
    );
    assert_eq!(
        peer.query_one("SELECT count(*) FROM app.ai_pool_reconcile_stage", &[])
            .await?
            .get::<_, i64>(0),
        0
    );
    // Only the two valid decks return. Bans, restricted copies and the
    // Canadian Highlander point cap still apply to recovery candidates.
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        ids[..2]
    );
    assert_eq!(
        peer.query_one(
            "SELECT count(*) FROM app.ai_system_pool_entry
        WHERE deck_id=ANY($1) AND stage2_verified AND deactivation_reason IS NULL
          AND legality_revision_id IS NOT NULL",
            &[&&ids[..2]]
        )
        .await?
        .get::<_, i64>(0),
        2
    );

    // The unchanged path cannot even take AccessShare on any deck data.
    // A stale explicit cursor is still an error after the final page.
    peer.batch_execute(
        "BEGIN; LOCK app.ai_system_pool_entry,app.deck,app.deck_entry,
        app.ai_pool_reconcile_stage IN ACCESS EXCLUSIVE MODE",
    )
    .await?;
    assert_pool_skipped(c).await?;
    peer.batch_execute("ROLLBACK").await?;
    assert_eq!(
        c.query_one(RECONCILE_PAGE, &[&ids[0], &1_i32])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::T_R_SERIALIZATION_FAILURE)
    );

    // Change only the selected manifest, then only the points publication. Each must
    // revisit the whole keyset, including previously disqualified entries.
    let changed = format!(
        "sha256:{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    c.query_one("SELECT app.publish_commander_bracket_manifest($1,'{LegalCard}','{}','{}','[]',0,clock_timestamp(),clock_timestamp())",&[&changed]).await?;
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;
    let cheaper: Uuid = peer
        .query_one(
            "INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
         VALUES('fixture:cheaper',clock_timestamp(),clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    peer.execute(
        "INSERT INTO app.format_card_points(format_id,legality_revision_id,definition_id,points)
         SELECT format_id,$1,definition_id,5 FROM app.format_card_points
         WHERE legality_revision_id=$2 AND definition_id=$3",
        &[&cheaper, &rev_cl, &defs[3]],
    )
    .await?;
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;
    for (revision, eligible) in [(cheaper, true), (rev_cl, false)] {
        peer.execute(
            "INSERT INTO app.canlander_points_sync_run(source_url,content_digest,entry_count,status,legality_revision_id)
             VALUES('fixture:points',$1,20,'published',$2)",
            &[&format!("sha256:{}{}",revision.simple(),revision.simple()),&revision],
        ).await?;
        assert_pool_pages(c, None, &order, 2, true).await?;
        assert_eq!(
            peer.query_one(
                "SELECT active FROM app.ai_system_pool_entry WHERE deck_id=$1",
                &[&ids[4]]
            )
            .await?
            .get::<_, bool>(0),
            eligible
        );
        assert_pool_skipped(c).await?;
    }

    // A later publication legalizes the banned Standard card. Reconsider
    // previously pruned entries, but never override another disable reason.
    peer.execute("UPDATE app.ai_system_pool_entry SET active=false,deactivation_reason='operator_disabled' WHERE deck_id=$1",&[&ids[1]]).await?;
    order.remove(second); // Operator-disabled decks are no longer eligible.
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;
    let new_rev: Uuid = peer
        .query_one(
            "INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
        VALUES('fixture:unban',clock_timestamp(),clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    peer.execute(
        "INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
        VALUES($1,$4,$5,'legal'),($2,$4,$5,'legal'),($3,$4,$5,'restricted')",
        &[&defs[0], &defs[1], &defs[2], &std_fmt, &new_rev],
    )
    .await?;
    assert_pool_pages(c, None, &order, 32, true).await?;
    assert_eq!(
        peer.query_one(checkpoint, &[])
            .await?
            .get::<_, Option<Uuid>>(0),
        None
    );
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        vec![ids[0], ids[2]]
    );
    assert_eq!(peer.query_one("SELECT legality_revision_id FROM app.ai_system_pool_entry WHERE deck_id=$1 AND deactivation_reason IS NULL",&[&ids[2]]).await?.get::<_,Uuid>(0),new_rev);
    assert_pool_skipped(c).await?;
    // A pool-only change invalidates completion. A second edit behind the
    // committed cursor invalidates continuation, even with unchanged rules.
    peer.execute(
        "UPDATE app.ai_system_pool_entry SET tier='starter' WHERE deck_id=$1",
        &[&ids[0]],
    )
    .await?;
    assert_pool_pages(c, None, &order[..=first], 1, false).await?;
    peer.execute(
        "UPDATE app.ai_system_pool_entry SET tier='competitive' WHERE deck_id=$1",
        &[&ids[0]],
    )
    .await?;
    assert_eq!(
        c.query_one(RECONCILE_PAGE, &[&ids[0], &1_i32])
            .await
            .unwrap_err()
            .code(),
        Some(&SqlState::T_R_SERIALIZATION_FAILURE)
    );
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;

    // Publish a new sealed list with two restricted copies. A prior approval
    // must not survive a deck edit that leaves the pool row untouched.
    let revision = Uuid::new_v4();
    peer.batch_execute("BEGIN").await?;
    peer.execute(
        "INSERT INTO app.deck_revision(id,deck_id,revision_number,created_at)
        VALUES($1,$2,2,clock_timestamp())",
        &[&revision, &ids[0]],
    )
    .await?;
    peer.execute(
        "INSERT INTO app.deck_entry(revision_id,definition_id,section,quantity)
        VALUES($1,$2,'main',2)",
        &[&revision, &defs[2]],
    )
    .await?;
    peer.execute(
        "UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=$1",
        &[&revision],
    )
    .await?;
    peer.execute(
        "UPDATE app.deck SET current_revision_id=$1 WHERE id=$2",
        &[&revision, &ids[0]],
    )
    .await?;
    peer.batch_execute("COMMIT").await?;
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        vec![ids[2]]
    );
    assert_pool_skipped(c).await?;

    // Removing and reinserting an operator-disabled member changes the pool
    // version but never grants eligibility. Contended shards must not block.
    peer.execute(
        "CREATE TEMP TABLE saved_member AS SELECT * FROM app.ai_system_pool_entry WHERE deck_id=$1",
        &[&ids[1]],
    )
    .await?;
    let writer = connection().await?;
    writer
        .batch_execute("BEGIN; SELECT id FROM app.read_generation WHERE scope='ai_pool' FOR UPDATE")
        .await?;
    peer.batch_execute("SET lock_timeout='500ms'").await?;
    assert_eq!(
        peer.execute(
            "DELETE FROM app.ai_system_pool_entry WHERE deck_id=$1",
            &[&ids[1]]
        )
        .await?,
        1
    );
    writer.batch_execute("ROLLBACK").await?;
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;
    peer.batch_execute("INSERT INTO app.ai_system_pool_entry SELECT * FROM saved_member")
        .await?;
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;
    assert_eq!(
        peer.query_one(active, &[&ids])
            .await?
            .get::<_, Vec<Uuid>>(0),
        vec![ids[2]]
    );
    // The cleanup exception to sealed-entry immutability also invalidates
    // completion without any pointer or membership update.
    peer.batch_execute("BEGIN; SET LOCAL spellwake.deleting_unreferenced_deck='on'")
        .await?;
    assert_eq!(
        peer.execute(
            "DELETE FROM app.deck_entry WHERE revision_id=$1",
            &[&revision]
        )
        .await?,
        1
    );
    peer.batch_execute("COMMIT").await?;
    assert_pool_pages(c, None, &order, 2, true).await?;
    assert_pool_skipped(c).await?;

    // The empty set has a durable completion too.
    peer.batch_execute("DELETE FROM app.ai_system_pool_entry")
        .await?;
    assert_pool_pages(c, None, &[], 32, true).await?;
    assert_pool_skipped(c).await?;
    c.batch_execute("RESET ROLE; RESET statement_timeout")
        .await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn v6_five_slot_supply_ballot_and_quarterly_sweep_execute_cleanly() -> TestResult {
    let c = connection().await?;

    // Sweep must succeed even when called on an empty/minimal `app.season` table (IF FOUND guard).
    let sweep_empty: Value = c
        .query_one("SELECT app.sweep_quarterly_seasons_and_supply()", &[])
        .await?
        .get(0);
    assert!(sweep_empty.is_object(), "{sweep_empty}");

    // Build a v6 2+2+1 ballot: 4 premier candidates (2 winners), 3 supplemental (2 winners), 3 deep_cut (1 winner).
    let slot_kinds = [
        "premier",
        "premier",
        "premier",
        "premier",
        "supplemental",
        "supplemental",
        "supplemental",
        "deep_cut",
        "deep_cut",
        "deep_cut",
    ];
    let mut candidates = Vec::new();
    let mut sets = Vec::new();
    for slot_kind in slot_kinds {
        let p = pricing::product(&c, true).await?;
        let set_id: Uuid = c
            .query_one(
                "SELECT set_id FROM app.booster_product WHERE id=$1",
                &[&p.product],
            )
            .await?
            .get(0);
        sets.push(set_id);
        candidates.push(json!({
            "setId": set_id,
            "slotKind": slot_kind,
            "products": [{
                "recipeId": p.recipe,
                "weight": "1",
                "normalQuantity": "100",
                "modifierN": "1",
                "modifierD": "1",
                "modifierRef": HASH
            }]
        }));
    }
    let manifest = json!({
        "version": "supply-ballot-v1",
        "supplyCoefficient": "76",
        "sourceRef": HASH,
        "tieSeed": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "candidates": candidates
    });

    // Verify `open_supply_ballot` accepts v6 `slotKind` candidates on the upcoming quarter
    // (or rejects during the final 168h post-cutoff freeze and falls back to a votable successor).
    let (upcoming_season, opened) =
        super::supply_ballot_integrity::open_votable_season(&c, &manifest, "fixture:v6-open", 9)
            .await?;
    assert_eq!(opened["status"], "success", "{opened}");

    // Seed a closed historical season (2012 Q1) with an accepted v6 ballot opening receipt so
    // `finalize_quarterly_supply` runs immediately through `check_quarterly_drop_source`.
    let season: Uuid = c
        .query_one(
            "INSERT INTO app.season(year,quarter,start_at,end_at,policy_ref,state) VALUES(2012,1,'2012-01-01T00:00:00Z','2012-04-01T00:00:00Z','fixture:v6','planned') RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let open_receipt: Uuid = c
        .query_one(
            "INSERT INTO app.command_receipt(principal_key,scope,target_ref,request_ref,payload_hash,state,result_ref,normalized_source) VALUES('supply-season:'||$1::uuid::text,'supply_ballot_open_v1',$1::uuid::text,'initial',app.auth_json_hash($2),'pending','',$2::jsonb||jsonb_build_object('openedAt','2011-10-08T00:00:00.000000Z')) RETURNING id",
            &[&season, &manifest],
        )
        .await?
        .get(0);
    c.query_one(
        "SELECT app.finish_account_command($1,true,jsonb_build_object('resourceId',$2::uuid))",
        &[&open_receipt, &season],
    )
    .await?;

    // Seed 3 distinct voters with completed real games in 2011-11 (prior quarter) -> total_population = 3, quantity = 76.
    let mut voters = Vec::new();
    for _ in 0..3 {
        let f = game_scope::seed(&c).await?;
        c.execute(
            "UPDATE app.game SET state='completed' WHERE id=$1",
            &[&f.game],
        )
        .await?;
        c.execute(
            "INSERT INTO app.game_participation(game_id,match_seat_id,account_id,own_turns,real_game,reason,completed_at,accepted_revision) VALUES($1,$2,$3,3,true,'fixture:v6-vote','2011-11-15T00:00:00Z',0)",
            &[&f.game, &f.seat, &f.account],
        )
        .await?;
        voters.push(f.account);
    }

    // Exercise live `replace_supply_ballot` quota enforcement on the open upcoming season:
    // 3 Premier picks must be rejected; a valid 2+2+1 ballot must succeed.
    let bad_vote: Value = c
        .query_one(
            "SELECT app.replace_supply_ballot($1,$2,$3,$4)",
            &[
                &voters[0],
                &upcoming_season,
                &vec![sets[0], sets[1], sets[2]],
                &Uuid::new_v4(),
            ],
        )
        .await?
        .get(0);
    assert_eq!(bad_vote["status"], "fail", "{bad_vote}");

    let live_vote: Value = c
        .query_one(
            "SELECT app.replace_supply_ballot($1,$2,$3,$4)",
            &[
                &voters[0],
                &upcoming_season,
                &vec![sets[0], sets[1], sets[4], sets[5], sets[7]],
                &Uuid::new_v4(),
            ],
        )
        .await?
        .get(0);
    assert_eq!(live_vote["status"], "success", "{live_vote}");

    // Voter 0 approves only sets[0] (weight = 2520/1 = 2520); Voter 1 approves 5 sets (weight = 2520/5 = 504 each).
    c.batch_execute("BEGIN; SET LOCAL session_replication_role = 'replica';")
        .await?;
    c.execute(
        "INSERT INTO app.set_ballot(season_id,account_id,set_id,revision) VALUES($1,$2,$3,1)",
        &[&season, &voters[0], &sets[0]],
    )
    .await?;
    for pick in [sets[0], sets[1], sets[4], sets[5], sets[7]] {
        c.execute(
            "INSERT INTO app.set_ballot(season_id,account_id,set_id,revision) VALUES($1,$2,$3,1)",
            &[&season, &voters[1], &pick],
        )
        .await?;
    }
    c.batch_execute("COMMIT").await?;

    let finalized: Value = c
        .query_one("SELECT app.finalize_quarterly_supply($1)", &[&season])
        .await?
        .get(0);
    assert_eq!(finalized["status"], "success", "{finalized}");

    // Verify exact 5-slot community drop committed (`quarterly-real-game-v6`) and `check_quarterly_drop_source` passed at COMMIT!
    let drops = c
        .query(
            "SELECT set_id, quantity::text AS quantity_text, policy_ref FROM app.supply_drop WHERE season_id=$1 ORDER BY quantity DESC, set_id ASC",
            &[&season],
        )
        .await?;
    assert_eq!(
        drops.len(),
        5,
        "v6 ballot without Crucible rotation must commit exactly 5 winning sets"
    );
    assert!(
        drops
            .iter()
            .all(|r| r.get::<_, String>(2) == "quarterly-real-game-v6")
    );
    // sets[0] received 2520 + 504 = 3024 weight, strictly greater than every other winner (504 each).
    assert_eq!(drops[0].get::<_, Uuid>(0), sets[0]);
    let top_qty: i64 = drops[0].get::<_, String>(1).parse()?;
    let second_qty: i64 = drops[1].get::<_, String>(1).parse()?;
    assert!(
        top_qty > second_qty,
        "clamped 1/m proportional weighting must allocate strictly more supply to sets[0] ({top_qty} vs {second_qty})"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn weekly_limited_calendar_assigns_distinct_sets_per_slot() -> TestResult {
    let mut c = connection().await?;
    let tx = c.transaction().await?;

    // Clear existing scheduled occurrences inside this rolled-back transaction and seed
    // 10 flagship play_booster expansions so the 8 Fri/Sat core Limited slots draw from a full pool.
    tx.batch_execute(
        "DELETE FROM app.collection_scheduled_occurrence;
         DELETE FROM app.automated_release_schedule;",
    )
    .await?;

    for idx in 0..10_i32 {
        let code = format!("DL{idx}");
        let ext_ref = format!("scryfall-set-distinct-limited-{idx}-{}", Uuid::new_v4());
        let set_id: Uuid = tx
            .query_one(
                "INSERT INTO app.card_set(external_set_ref,name,code,set_type,released_at)
                 VALUES($1,$2,$3,'expansion',CURRENT_DATE - ($4::int * interval '15 days'))
                 RETURNING id",
                &[
                    &ext_ref,
                    &format!("Distinct Limited Set {idx}"),
                    &code,
                    &(idx + 1),
                ],
            )
            .await?
            .get(0);
        tx.execute(
            "INSERT INTO app.sealed_product(
                sku_key,set_id,set_code,title,product_line,physical_model_kind,
                msrp_usd_cents,base_price_coins,pack_equivalent_units,recipe_json,active,is_container
             ) VALUES(
                $1,$2,$3,$4,'play_booster','booster_pack',
                549,500,1,'[{\"sheet\":\"common\",\"count\":14}]'::jsonb,true,false
             )",
            &[
                &format!("dl{idx}-play-booster-{}", Uuid::new_v4().simple()),
                &set_id,
                &code,
                &format!("Distinct Limited Set {idx} Play Booster"),
            ],
        )
        .await?;
    }

    let inserted: i32 = tx
        .query_one(
            "SELECT app.materialize_collection_calendar_horizon(14)",
            &[],
        )
        .await?
        .get(0);
    assert!(inserted >= 40, "expected full schedule, got {inserted}");

    // Find the first complete Mon-Sun ISO week inside the 14-day horizon and confirm all 8
    // core Fri/Sat Limited slots (two Keeper Drafts, one Phantom Draft and one Sealed per format) use
    // 8 distinct sets.
    let rows = tx
        .query(
            "WITH core_limited AS (
               SELECT
                 ((o.starts_at AT TIME ZONE 'America/New_York')::date - date '1970-01-05') / 7 AS week_idx,
                 o.idempotency_key,
                 upper(o.set_code) AS set_code
               FROM app.collection_scheduled_occurrence o
               WHERE o.event_kind IN ('friday_night_draft', 'sealed_challenge')
                 AND o.schedule_id IS NOT NULL
                 AND o.set_code IS NOT NULL
             ),
             full_week AS (
               SELECT week_idx
               FROM core_limited
               GROUP BY week_idx
               HAVING count(*) = 8
               ORDER BY week_idx ASC
               LIMIT 1
             )
             SELECT c.idempotency_key, c.set_code
             FROM core_limited c
             JOIN full_week fw ON fw.week_idx = c.week_idx
             ORDER BY c.idempotency_key",
            &[],
        )
        .await?;

    assert_eq!(
        rows.len(),
        8,
        "expected 8 core Limited slots in a full week"
    );
    let sets: Vec<String> = rows.iter().map(|r| r.get::<_, String>(1)).collect();
    let unique: std::collections::BTreeSet<&str> = sets.iter().map(String::as_str).collect();
    assert_eq!(
        unique.len(),
        8,
        "expected 8 distinct sets across Fri/Sat core Limited events, got {sets:?}"
    );

    tx.rollback().await?;
    Ok(())
}
