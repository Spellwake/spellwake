//! Real metadata/RLS qualification; fixture labels do not publish a production catalogue.
use super::{TestResult, account, connection, set_auth_claims};
use serde_json::{Value, json};
use spellwake_application::{
    ApiResponse,
    catalogue::{CardPage, CatalogueLabels, CatalogueLookup, PrintingPage},
};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn dynamic_boot_migrations_do_not_invert_v110_writer_locks() -> TestResult {
    let writer = connection().await?;
    let deploy = connection().await?;
    let pid: i32 = deploy
        .query_one("SELECT pg_backend_pid()", &[])
        .await?
        .get(0);
    // Replay each live-table migration while a v110 registration holds its
    // earlier lock. The writer must still be able to take its next lock without
    // waiting behind DDL. In particular v110 reads Commander before programs.
    for (first, next, migration) in [
        (
            "SELECT 1 FROM app.dynamic_commander_input LIMIT 1",
            "app.release_card_program, app.release_standard_admission",
            include_str!("../../supabase/migrations/20270102080754_dynamic_commander_overlap.sql"),
        ),
        (
            "LOCK TABLE app.dynamic_commander_input IN ROW EXCLUSIVE MODE",
            "app.release_card_program, app.release_standard_admission",
            include_str!("../../supabase/migrations/20270102080755_seal_commander_admission.sql"),
        ),
        (
            "LOCK TABLE app.release_standard_admission IN ROW EXCLUSIVE MODE",
            "app.release_card_program, app.dynamic_commander_input",
            include_str!("../../supabase/migrations/20270102080756_seal_standard_admission.sql"),
        ),
        (
            "LOCK TABLE app.release_card_program IN ROW EXCLUSIVE MODE",
            "app.dynamic_commander_input, app.release_standard_admission",
            include_str!("../../supabase/migrations/20270102080757_dynamic_release_boot.sql"),
        ),
    ] {
        let migration = migration.trim_end().strip_suffix("COMMIT;").unwrap();
        writer.batch_execute(&format!("BEGIN; {first}")).await?;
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
                    "LOCK TABLE {next} IN ROW EXCLUSIVE MODE NOWAIT; COMMIT"
                ))
                .await
        };
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            tokio::try_join!(deploy.batch_execute(migration), finish_writer)
        })
        .await??;
        // Also catch a second DDL statement *after* the blocked statement.
        // Pause immediately before COMMIT and verify both other tables
        // remain writable for the full duration of the deployment step.
        writer
            .batch_execute(&format!(
                "BEGIN; LOCK TABLE {next} IN ROW EXCLUSIVE MODE NOWAIT; COMMIT"
            ))
            .await?;
        deploy.batch_execute("COMMIT").await?;
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn dynamic_boot_elects_one_uploader_and_recovers_an_abandoned_lease() -> TestResult {
    let release = Uuid::new_v4();
    let mut workers = Vec::new();
    for _ in 0..5 {
        let client = connection().await?;
        client.batch_execute("SET ROLE service_role").await?;
        workers.push((client, Uuid::new_v4()));
    }
    let claim = "SELECT app.claim_dynamic_release_upload($1,$2)";
    let results =
        futures::future::try_join_all(workers.iter().map(|(client, worker)| async move {
            Ok::<_, tokio_postgres::Error>(
                client
                    .query_one(claim, &[&release, worker])
                    .await?
                    .get::<_, bool>(0),
            )
        }))
        .await?;
    assert_eq!(results.iter().filter(|won| **won).count(), 1);
    let loser = &workers[results.iter().position(|won| !won).unwrap()];
    let admin = connection().await?;
    admin
        .execute(
            "UPDATE app.dynamic_release_boot SET expires_at=now() WHERE release_id=$1",
            &[&release],
        )
        .await?;
    assert!(
        loser
            .0
            .query_one(claim, &[&release, &loser.1])
            .await?
            .get::<_, bool>(0)
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn dynamic_boot_checks_exact_inputs_completeness_and_current_commander() -> TestResult {
    let mut client = connection().await?;
    let tx = client.transaction().await?;
    tx.batch_execute(include_str!("dynamic_release_boot.sql"))
        .await?;
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn concurrent_constructed_registration_reuses_the_committed_successor() -> TestResult {
    let mut first = connection().await?;
    let second = connection().await?;
    let parent = Uuid::new_v4();
    let successor = Uuid::new_v4();
    let card = Uuid::new_v4();
    let revision = Uuid::new_v4();
    let hash = format!("sha256:{}", "a".repeat(64));
    first.execute(
        "WITH parent AS (
           INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
           VALUES($1,$1::uuid::text,$2,$2,$2,$2)
         ), card AS (
           INSERT INTO app.card_definition(id,oracle_ref,name)
           VALUES($3,'scryfall:oracle:' || $3::uuid::text,'Concurrent registration') RETURNING id
         )
         INSERT INTO app.card_definition_revision(id,definition_id,revision_ref,rules_text_ref)
         SELECT $4,id,$4::uuid::text,'fixture' FROM card",
        &[&parent, &hash, &card, &revision],
    ).await?;
    let manifest = json!({
        "schema": "spellwake-accepted-constructed-v2",
        "releaseId": successor,
        "cards": [{"definitionRevisionId":revision,"oracleId":card,"program":hash,"standardLegal":true}]
    }).to_string();
    const REGISTER: &str = "SELECT app.register_dynamic_constructed_release($1,$2,$2,$2,$2,$3)";
    let pid: i32 = second
        .query_one("SELECT pg_backend_pid()", &[])
        .await?
        .get(0);
    let retry = connection().await?;
    retry.batch_execute("SET ROLE service_role").await?;
    let worker = Uuid::new_v4();
    let lease = retry
        .query_one(
            "SELECT pg_backend_pid(), app.claim_dynamic_release_upload($1,$2)",
            &[&successor, &worker],
        )
        .await?;
    let retry_pid: i32 = lease.get(0);
    assert!(lease.get::<_, bool>(1));
    let tx = first.transaction().await?;
    let evidence: String = tx
        .query_one(
            "SELECT app.register_leased_dynamic_release('constructed',$1,$2,$3,$4,$4,$4,$4,$5)",
            &[&successor, &worker, &parent, &hash, &manifest],
        )
        .await?
        .get(0);
    // Simulate an HTTP timeout. The first probe misses the uncommitted
    // completion, then renewal blocks behind it while a v110 upload waits too.
    const PROBE: &str = "SELECT app.read_registered_dynamic_release_pin(
        'constructed',$1,$2,$3,$4,$4,$4,$4,NULL,NULL)->>'pin'";
    let args: &[&(dyn tokio_postgres::types::ToSql + Sync)] =
        &[&successor, &evidence, &parent, &hash];
    assert_eq!(
        retry
            .query_one(PROBE, args)
            .await?
            .get::<_, Option<String>>(0),
        None
    );
    let renewal = tokio::spawn(async move {
        let renewed = retry
            .query_one(
                "SELECT app.renew_dynamic_release_upload($1,$2)",
                &[&successor, &worker],
            )
            .await;
        (retry, renewed)
    });
    let legacy_hash = hash.clone();
    let waiting = tokio::spawn(async move {
        second
            .query_one(REGISTER, &[&parent, &legacy_hash, &manifest])
            .await
    });
    super::wait_for_database_lock(tx.client(), pid).await?;
    super::wait_for_database_lock(tx.client(), retry_pid).await?;
    tx.commit().await?;
    let (retry, renewed) = renewal.await?;
    assert!(!renewed?.get::<_, bool>(0));
    assert_eq!(
        retry.query_one(PROBE, args).await?.get::<_, String>(0),
        evidence
    );
    assert_eq!(waiting.await??.get::<_, String>(0), evidence);
    let row = first
        .query_one(
            "SELECT q.evidence_ref, p.definition_revision_id, s.definition_ids
         FROM app.qualified_release q
         JOIN app.release_card_program p ON p.release_id=q.id
         JOIN app.release_standard_admission s ON s.release_id=q.id
         WHERE q.id=$1",
            &[&successor],
        )
        .await?;
    assert_eq!(row.get::<_, String>(0), evidence);
    assert_eq!(row.get::<_, Uuid>(1), revision);
    assert_eq!(row.get::<_, Vec<Uuid>>(2), vec![card]);
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn standard_bot_draw_obeys_db_and_native_release() -> TestResult {
    let mut client = connection().await?;
    let tx = client.transaction().await?;
    tx.batch_execute(
        r#"
DO $test$
DECLARE
  parent uuid := gen_random_uuid();
  release uuid;
  fmt uuid;
  legality uuid := gen_random_uuid();
  card uuid := gen_random_uuid();
  revision uuid := gen_random_uuid();
  printing uuid := gen_random_uuid();
  pool_deck uuid := gen_random_uuid();
  deck_rev uuid := gen_random_uuid();
  card_set uuid := gen_random_uuid();
  cosmetics uuid[];
  h text := 'sha256:' || repeat('a',64);
  manifest jsonb;
  pick jsonb;
  accepted boolean;
BEGIN
  INSERT INTO app.format(key,name) VALUES('standard','Standard')
    ON CONFLICT(key) DO UPDATE SET name=EXCLUDED.name RETURNING id INTO fmt;
  INSERT INTO app.legality_revision(id,source_ref,effective_at,imported_at)
    VALUES(legality,legality::text,now(),now());
  INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
    VALUES(parent,parent::text,h,h,h,h);
  INSERT INTO app.card_definition(id,oracle_ref,name,stage2_playable)
    VALUES(card,'scryfall:oracle:'||card,'Pool card',true);
  INSERT INTO app.card_definition_revision(id,definition_id,revision_ref,rules_text_ref)
    VALUES(revision,card,revision::text,'fixture');
  INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
    VALUES(card,fmt,legality,'legal');
  INSERT INTO app.card_set(id,external_set_ref,name) VALUES(card_set,card_set::text,'Pool set');
  INSERT INTO app.printing(id,definition_id,set_id,external_printing_ref,rarity,finish,image_ref)
    VALUES(printing,card,card_set,printing::text,'rare','nonfoil','fixture');
  WITH added AS (
    INSERT INTO app.cosmetic(kind,asset_ref,state,is_free)
    SELECT k,pool_deck::text||k,'active',true FROM unnest(ARRAY['back','dice','sleeve']) k RETURNING id,kind
  ) SELECT array_agg(id ORDER BY kind) INTO cosmetics FROM added;
  INSERT INTO app.deck(id,source_kind,system_pool_ref,source_manifest_ref,mode,format_id,name,back_id,dice_id,sleeve_id)
    VALUES(pool_deck,'system_pool','pool:'||pool_deck,'manifest:'||pool_deck,'open',fmt,'Pool',cosmetics[1],cosmetics[2],cosmetics[3]);
  INSERT INTO app.deck_revision(id,deck_id,revision_number,created_at) VALUES(deck_rev,pool_deck,1,now());
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    VALUES(deck_rev,card,printing,'main',1);
  UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=deck_rev;
  UPDATE app.deck SET current_revision_id=deck_rev WHERE id=pool_deck;
  INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,stage2_verified,active,legality_revision_id)
    VALUES(pool_deck,'standard','mtgjson_precon',pool_deck::text,'competitive',true,true,legality);

  -- Same source card, program and database rules. Only the engine decision changes.
  FOREACH accepted IN ARRAY ARRAY[true,false] LOOP
    release := gen_random_uuid();
    manifest := jsonb_build_object('schema','spellwake-accepted-constructed-v2','releaseId',release,
      'cards', jsonb_build_array(jsonb_build_object('definitionRevisionId',revision,'oracleId',card,
        'program',h,'standardLegal',accepted)));
    PERFORM app.register_dynamic_constructed_release(parent,h,h,h,h,manifest::text);
    pick := app.select_ai_pool_deck(jsonb_build_object('formatId',fmt,'playMode','collection',
      'releaseId',release,'legalityRevisionId',legality));
    IF (pick->>'found')::boolean IS DISTINCT FROM accepted
      OR (accepted AND (pick->>'deckRevisionId')::uuid IS DISTINCT FROM deck_rev) THEN
      RAISE EXCEPTION 'Wrong Standard bot selection (expected %): %',accepted,pick;
    END IF;
  END LOOP;
END
$test$;
"#,
    )
    .await?;
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn commander_startup_skips_unpublished_and_empty_revisions() -> TestResult {
    let mut client = connection().await?;
    let tx = client.transaction().await?;
    let card = Uuid::new_v4();
    tx.execute(
        "INSERT INTO app.card_definition(id,oracle_ref,name) VALUES($1,$1::uuid::text,'Test card')",
        &[&card],
    )
    .await?;
    let format: Uuid = tx
        .query_one(
            "INSERT INTO app.format(key,name) VALUES('commander','Commander')
         ON CONFLICT (key) DO UPDATE SET name=EXCLUDED.name RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let eligible = Uuid::new_v4();
    let empty = Uuid::new_v4();
    let future = Uuid::new_v4();
    tx.execute(
        "INSERT INTO app.legality_revision(id,source_ref,effective_at,imported_at) VALUES
           ($1,$1::uuid::text,now(),now()),
           ($2,$2::uuid::text,now() + interval '1 microsecond',now()),
           ($3,$3::uuid::text,now() + interval '1 day',now())",
        &[&eligible, &empty, &future],
    )
    .await?;
    tx.execute(
        "INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
         VALUES ($1,$2,$3,'legal'),($1,$2,$4,'legal')",
        &[&card, &format, &eligible, &future],
    )
    .await?;
    let actual: Option<Uuid> = tx
        .query_one("SELECT app.latest_commander_legality_revision()", &[])
        .await?
        .get(0);
    assert_eq!(actual, Some(eligible));
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn catalogue_lookup_preserves_exact_printing_labels_and_privacy_without_inventory()
-> TestResult {
    let client = connection().await?;
    let (_, subject) = account(&client).await?;
    let prefix = format!("Catalogue {} %_", Uuid::new_v4().simple());
    let name = format!("{prefix}★");
    let definitions = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    for (id, label) in [
        (definitions[0], name.clone()),
        (definitions[1], name.clone()),
        (definitions[2], format!("{}★", prefix.replace("%_", "ab"))),
    ] {
        client
            .execute(
                "INSERT INTO app.card_definition(id,oracle_ref,name) VALUES($1,$1::uuid::text,$2)",
                &[&id, &label],
            )
            .await?;
    }
    let set = Uuid::new_v4();
    let unknown_set = Uuid::new_v4();
    let code = format!("q{}", &set.simple().to_string()[..10]);
    client.execute("INSERT INTO app.card_set(id,external_set_ref,name,code) VALUES($1,$1::uuid::text,'Known set',$2)", &[&set,&code]).await?;
    client.execute("INSERT INTO app.card_set(id,external_set_ref,name) VALUES($1,$1::uuid::text,'Unknown labels')", &[&unknown_set]).await?;
    let printing_ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let external = Uuid::new_v4().to_string();
    for (id, finish) in [(printing_ids[0], "nonfoil"), (printing_ids[1], "foil")] {
        client.execute("INSERT INTO app.printing(id,definition_id,set_id,external_printing_ref,rarity,finish,image_ref,collector_number,language) VALUES($1,$2,$3,$4,'rare',$5,'private:catalogue-art','123a★','en')", &[&id,&definitions[0],&set,&external,&finish]).await?;
    }
    client.execute("INSERT INTO app.printing(id,definition_id,set_id,external_printing_ref,rarity,finish,image_ref) VALUES($1,$2,$3,$1::uuid::text,'rare','etched','private:catalogue-art')", &[&printing_ids[2],&definitions[0],&unknown_set]).await?;
    let variant_printing = Uuid::new_v4();
    client.execute("INSERT INTO app.printing(id,definition_id,set_id,external_printing_ref,rarity,finish,image_ref,collector_number,language) VALUES($1,$2,$3,$1::uuid::text,'rare','nonfoil','private:catalogue-art','124b','en')", &[&variant_printing,&definitions[1],&set]).await?;
    set_auth_claims(&client, subject).await?;
    let page: Value = client
        .query_one("SELECT app.read_my_cards($1,false,NULL,100)", &[&prefix])
        .await?
        .get(0);
    let page: ApiResponse<CardPage> = serde_json::from_value(page)?;
    match page {
        ApiResponse::Success { data } => {
            data.validate_after(None, 100)?;
            let ids: Vec<_> = data.items.iter().map(|card| card.id).collect();
            let mut expected = definitions[..2].to_vec();
            expected.sort();
            assert_eq!(ids, expected);
        }
        _ => panic!("card lookup failed"),
    }
    let exact: Value = client
        .query_one(
            "SELECT app.read_my_cards($1,true,NULL,1)",
            &[&name.to_lowercase()],
        )
        .await?
        .get(0);
    let mut named_ids = definitions[..2].to_vec();
    named_ids.sort();
    assert_eq!(exact["data"]["items"][0]["id"], named_ids[0].to_string());
    assert_eq!(exact["data"]["nextCursor"], named_ids[0].to_string());
    let next: Value = client
        .query_one(
            "SELECT app.read_my_cards($1,true,$2,1)",
            &[&name, &named_ids[0]],
        )
        .await?
        .get(0);
    assert_eq!(next["data"]["items"][0]["id"], named_ids[1].to_string());
    assert_eq!(next["data"]["nextCursor"], named_ids[1].to_string());
    let page: Value = client
        .query_one(
            "SELECT app.read_my_printings($1,NULL,NULL,NULL,NULL,100)",
            &[&definitions[0]],
        )
        .await?
        .get(0);
    let page: ApiResponse<PrintingPage> = serde_json::from_value(page)?;
    match page {
        ApiResponse::Success { data } => {
            data.validate_after(Some(definitions[0]), None, 100)?;
            assert_eq!(data.items.len(), 3);
            let known = data
                .items
                .iter()
                .find(|printing| printing.id == printing_ids[0])
                .unwrap();
            assert_eq!(known.collector_number.as_deref(), Some("123a★"));
            assert_eq!(known.language.as_deref(), Some("en"));
            let missing = data
                .items
                .iter()
                .find(|printing| printing.id == printing_ids[2])
                .unwrap();
            assert!(
                missing.collector_number.is_none()
                    && missing.language.is_none()
                    && missing.set.code.is_none()
            );
        }
        _ => panic!("printing lookup failed"),
    }
    let named: Value = client
        .query_one(
            "SELECT app.read_my_printings(NULL,$1,NULL,NULL,NULL,100)",
            &[&name],
        )
        .await?
        .get(0);
    assert_eq!(named["data"]["items"].as_array().unwrap().len(), 4);
    let filtered: Value = client
        .query_one(
            "SELECT app.read_my_printings(NULL,$1,$2,'123a★',NULL,100)",
            &[&name, &code.to_uppercase()],
        )
        .await?
        .get(0);
    let filtered: ApiResponse<PrintingPage> = serde_json::from_value(filtered)?;
    match filtered {
        ApiResponse::Success { data } => {
            data.validate_after(None, None, 100)?;
            assert_eq!(data.items.len(), 2);
            assert!(
                data.items
                    .iter()
                    .all(|printing| printing.definition_id == definitions[0])
            );
        }
        _ => panic!("precise printing lookup failed"),
    }
    let request = CatalogueLookup {
        definition_ids: vec![definitions[0], Uuid::new_v4()],
        printing_ids: vec![printing_ids[0], printing_ids[2], Uuid::new_v4()],
    };
    let resolved: Value = client
        .query_one(
            "SELECT app.read_my_catalogue($1,$2)",
            &[&request.definition_ids, &request.printing_ids],
        )
        .await?
        .get(0);
    assert!(!resolved.to_string().contains("private:catalogue-art"));
    let resolved: ApiResponse<CatalogueLabels> = serde_json::from_value(resolved)?;
    match resolved {
        ApiResponse::Success { data } => {
            data.validate(&request)?;
            assert_eq!(data.cards.len(), 1);
            assert_eq!(data.printings.len(), 2);
        }
        _ => panic!("metadata batch failed"),
    }
    let duplicate = vec![definitions[0], definitions[0]];
    let denied: Value = client
        .query_one("SELECT app.read_my_catalogue($1,'{}')", &[&duplicate])
        .await?
        .get(0);
    assert_eq!(denied, json!({"status":"fail","data":{"query":"invalid"}}));
    assert!(
        client
            .query_one(
                "SELECT image_ref FROM app.printing WHERE id=$1",
                &[&printing_ids[0]]
            )
            .await
            .is_err()
    );
    assert!(
        client
            .execute(
                "UPDATE app.card_definition SET name='Forbidden' WHERE id=$1",
                &[&definitions[0]]
            )
            .await
            .is_err()
    );
    client.batch_execute("RESET ROLE").await?;
    client
        .execute(
            "UPDATE auth.users SET banned_until=clock_timestamp()+interval '1 day' WHERE id=$1",
            &[&subject],
        )
        .await?;
    client.batch_execute("SET ROLE authenticated").await?;
    let revoked: Value = client
        .query_one("SELECT app.read_my_cards($1,false,NULL,100)", &[&prefix])
        .await?
        .get(0);
    assert_eq!(
        revoked,
        json!({"status":"fail","data":{"session":"unauthorized"}})
    );
    let visible: i64 = client
        .query_one(
            "SELECT count(*) FROM app.card_definition WHERE id=ANY($1)",
            &[&definitions.to_vec()],
        )
        .await?
        .get(0);
    assert_eq!(visible, 0);
    client.batch_execute("RESET ROLE; SET ROLE anon").await?;
    assert!(
        client
            .query_one("SELECT app.read_my_cards('',false,NULL,100)", &[])
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn set_discovery_uses_literal_name_or_code_search_and_caller_rls() -> TestResult {
    let client = connection().await?;
    let (_, subject) = account(&client).await?;
    let prefix = format!("Set {}", Uuid::new_v4().simple());
    let mut ids = [Uuid::new_v4(), Uuid::new_v4()];
    ids.sort();
    for (id, name, code) in [
        (ids[0], format!("{prefix} %_"), Some("FiX")),
        (ids[1], format!("{prefix} plain"), None),
    ] {
        client.execute("INSERT INTO app.card_set(id,external_set_ref,name,code) VALUES($1,$1::uuid::text,$2,$3)",&[&id,&name,&code]).await?;
    }
    set_auth_claims(&client, subject).await?;
    let value: Value = client
        .query_one("SELECT app.read_my_sets($1,NULL,1)", &[&prefix])
        .await?
        .get(0);
    let page: spellwake_application::catalogue::SetPage =
        serde_json::from_value(value["data"].clone())?;
    page.validate_after(None, 1)?;
    assert_eq!(page.items[0].id, ids[0]);
    assert_eq!(page.next_cursor, Some(ids[0]));
    let value: Value = client
        .query_one("SELECT app.read_my_sets($1,$2,1)", &[&prefix, &ids[0]])
        .await?
        .get(0);
    let page: spellwake_application::catalogue::SetPage =
        serde_json::from_value(value["data"].clone())?;
    page.validate_after(Some(ids[0]), 1)?;
    assert_eq!(page.items[0].id, ids[1]);
    assert!(page.items[0].code.is_none());
    let value: Value = client
        .query_one(
            "SELECT app.read_my_sets($1,NULL,100)",
            &[&format!("{prefix} %_")],
        )
        .await?
        .get(0);
    assert_eq!(value["data"]["items"].as_array().unwrap().len(), 1);
    let value: Value = client
        .query_one("SELECT app.read_my_sets('fix',NULL,100)", &[])
        .await?
        .get(0);
    assert!(
        value["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == ids[0].to_string())
    );
    client.batch_execute("RESET ROLE").await?;
    for role in [
        "anon",
        "authenticated",
        "service_role",
        "supabase_auth_admin",
    ] {
        let allowed: bool = client
            .query_one(
                "SELECT has_function_privilege($1,'app.read_my_sets(text,uuid,integer)','EXECUTE')",
                &[&role],
            )
            .await?
            .get(0);
        assert_eq!(allowed, role == "authenticated");
    }
    let definer:bool=client.query_one("SELECT prosecdef FROM pg_proc WHERE oid='app.read_my_sets(text,uuid,integer)'::regprocedure",&[]).await?.get(0);
    assert!(!definer);
    client
        .execute(
            "UPDATE auth.users SET banned_until=clock_timestamp()+interval '1 hour' WHERE id=$1",
            &[&subject],
        )
        .await?;
    set_auth_claims(&client, subject).await?;
    let denied: Value = client
        .query_one("SELECT app.read_my_sets('',NULL,40)", &[])
        .await?
        .get(0);
    assert_eq!(denied["status"], "fail");
    Ok(())
}
