//! Real Postgres tests; use the isolated local database, never a production URL.
use spellwake_application::amount::Amount;
use std::error::Error;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error + Send + Sync>>;

// The current application schema table count (verified alongside whole_access.rs).
const APPLICATION_TABLE_COUNT: i64 = 223;
const APPLICATION_VIEW_COUNT: i64 = 12;

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn supervisor_lease_elects_one_of_five_and_fences_the_expired_worker() -> TestResult {
    let admin = connection().await?;
    let domain = "matchmaking";
    admin
        .execute(
            "DELETE FROM app.supervisor_lease WHERE domain=$1",
            &[&domain],
        )
        .await?;
    let claim = "SELECT app.claim_supervisor_lease($1,$2)";
    let mut clients = Vec::new();
    for _ in 0..5 {
        let c = connection().await?;
        c.batch_execute("SET ROLE service_role").await?;
        clients.push((c, Uuid::new_v4()));
    }
    let results = futures::future::try_join_all(clients.iter().map(|(c, worker)| {
        let domain = &domain;
        async move { c.query_one(claim, &[domain, worker]).await }
    }))
    .await?;
    let winners: Vec<_> = results
        .iter()
        .enumerate()
        .filter(|(_, row)| row.get::<_, bool>(0))
        .collect();
    assert_eq!(winners.len(), 1);
    let winner = winners[0].0;
    let (c, worker) = &clients[winner];
    let (_, other) = &clients[(winner + 1) % clients.len()];
    assert!(
        c.query_one(claim, &[&domain, worker])
            .await?
            .get::<_, bool>(0)
    );
    admin
        .execute(
            "UPDATE app.supervisor_lease SET expires_at=clock_timestamp() WHERE domain=$1",
            &[&domain],
        )
        .await?;
    assert!(
        c.query_one(claim, &[&domain, other])
            .await?
            .get::<_, bool>(0)
    );
    assert!(
        !c.query_one(claim, &[&domain, worker])
            .await?
            .get::<_, bool>(0)
    );
    for invalid in [
        ("unknown", *worker),
        ("clocks:owner", *worker),
        ("ai_binding", *worker),
        ("ai_limited", *worker),
        ("ai_fallback", *worker),
        ("ai_binding_normal", Uuid::nil()),
    ] {
        assert_eq!(
            c.query_one(claim, &[&invalid.0, &invalid.1])
                .await
                .unwrap_err()
                .code(),
            Some(&tokio_postgres::error::SqlState::INVALID_PARAMETER_VALUE)
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn supervisor_lease_secondary_loops_cannot_renew_stalled_primaries() -> TestResult {
    let mut c = connection().await?;
    let tx = c.transaction().await?;
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let claim = "SELECT app.claim_supervisor_lease($1,$2)";
    for (primary, secondary) in [
        ("lifecycle", "scheduled"),
        ("ai_binding_normal", "ai_limited_normal"),
        ("ai_limited_normal", "ai_binding_normal"),
        ("ai_limited_advanced", "ai_binding_advanced"),
        ("ai_binding_advanced", "ai_discovery"),
    ] {
        tx.execute(
            "DELETE FROM app.supervisor_lease WHERE domain IN ($1, $2)",
            &[&primary, &secondary],
        )
        .await?;
        assert!(
            tx.query_one(claim, &[&primary, &a])
                .await?
                .get::<_, bool>(0)
        );
        assert!(
            tx.query_one(claim, &[&secondary, &a])
                .await?
                .get::<_, bool>(0)
        );
        tx.execute(
            "UPDATE app.supervisor_lease SET expires_at = now() WHERE domain = $1",
            &[&primary],
        )
        .await?;
        assert!(
            tx.query_one(claim, &[&secondary, &a])
                .await?
                .get::<_, bool>(0)
        );
        assert!(
            tx.query_one(claim, &[&primary, &b])
                .await?
                .get::<_, bool>(0)
        );
        assert!(
            !tx.query_one(claim, &[&secondary, &b])
                .await?
                .get::<_, bool>(0)
        );
    }
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn supervisor_lease_complementary_tiers_can_poll_and_recover_independently() -> TestResult {
    let mut c = connection().await?;
    let tx = c.transaction().await?;
    tx.execute(
        "DELETE FROM app.supervisor_lease WHERE domain LIKE 'ai_%'",
        &[],
    )
    .await?;
    tx.batch_execute("SET LOCAL ROLE service_role").await?;
    let normal = Uuid::new_v4();
    let advanced = Uuid::new_v4();
    let claim = "SELECT app.claim_supervisor_lease($1,$2)";
    for (tier, worker, peer) in [("normal", normal, advanced), ("advanced", advanced, normal)] {
        let cleanup = format!("ai_cleanup_{tier}");
        // An outstanding cleanup claim must never block a capable worker.
        assert!(
            tx.query_one(claim, &[&cleanup, &peer])
                .await?
                .get::<_, bool>(0)
        );
        for domain in [format!("ai_binding_{tier}"), format!("ai_limited_{tier}")] {
            assert!(
                tx.query_one(claim, &[&domain, &worker])
                    .await?
                    .get::<_, bool>(0)
            );
            assert!(
                !tx.query_one(claim, &[&domain, &peer])
                    .await?
                    .get::<_, bool>(0)
            );
        }
        assert!(
            !tx.query_one(claim, &[&cleanup, &peer])
                .await?
                .get::<_, bool>(0)
        );
    }
    tx.rollback().await?;
    Ok(())
}

#[path = "database/game_scope.rs"]
mod game_scope;

#[path = "database/season_calendar.rs"]
mod season_calendar;

#[path = "database/lobbies.rs"]
mod lobbies;

#[path = "database/lobby_access.rs"]
mod lobby_access;

#[path = "database/tier_integrity.rs"]
mod tier_integrity;

#[path = "database/progression_integrity.rs"]
mod progression_integrity;

#[path = "database/result_integrity.rs"]
mod result_integrity;

#[path = "database/lobby_cleanup_integrity.rs"]
mod lobby_cleanup_integrity;

#[path = "database/source_race_integrity.rs"]
mod source_race_integrity;

#[path = "database/patreon_financial_integrity.rs"]
mod patreon_financial_integrity;

#[path = "database/ai_runtime_integrity.rs"]
mod ai_runtime_integrity;

#[path = "database/ai_ready_integrity.rs"]
mod ai_ready_integrity;

#[path = "database/room_start_integrity.rs"]
mod room_start_integrity;

#[path = "database/queue_intent_integrity.rs"]
mod queue_intent_integrity;

#[path = "database/lobby_entry_integrity.rs"]
mod lobby_entry_integrity;

#[path = "database/admission_integrity.rs"]
mod admission_integrity;

#[path = "database/admission_port_contracts.rs"]
mod admission_port_contracts;

#[path = "database/win_reward_integrity.rs"]
mod win_reward_integrity;

#[path = "database/replay_publication_integrity.rs"]
mod replay_publication_integrity;

#[path = "database/operational_terminal_integrity.rs"]
mod operational_terminal_integrity;

#[path = "database/recovery_integrity.rs"]
mod recovery_integrity;

#[path = "database/host_integrity.rs"]
mod host_integrity;

#[path = "database/monthly_activity_integrity.rs"]
mod monthly_activity_integrity;

#[path = "database/quest_assignment_integrity.rs"]
mod quest_assignment_integrity;

#[path = "database/quest_reroll_boundaries.rs"]
mod quest_reroll_boundaries;

#[path = "database/participation_integrity.rs"]
mod participation_integrity;

#[path = "database/controller_integrity.rs"]
mod controller_integrity;

#[path = "database/game_chat_integrity.rs"]
mod game_chat_integrity;

#[path = "database/ante_scope_integrity.rs"]
mod ante_scope_integrity;

#[path = "database/ai_budget_integrity.rs"]
mod ai_budget_integrity;

#[path = "database/reference_history_integrity.rs"]
mod reference_history_integrity;

#[path = "database/import_integrity.rs"]
mod import_integrity;

#[path = "database/auth_receipts.rs"]
mod auth_receipts;

#[path = "database/auth_sessions.rs"]
mod auth_sessions;

#[path = "database/auth_provenance.rs"]
mod auth_provenance;

#[path = "database/asset_lifecycle.rs"]
mod asset_lifecycle;

#[path = "database/stripe.rs"]
mod stripe;

#[path = "database/auth_identity.rs"]
mod auth_identity;

#[path = "database/auth_admission.rs"]
mod auth_admission;

#[path = "database/account_api.rs"]
mod account_api;

#[path = "database/current_session.rs"]
mod current_session;

#[path = "database/deletion.rs"]
mod deletion;

#[path = "database/retirement.rs"]
mod retirement;

#[path = "database/inventory.rs"]
mod inventory;

#[path = "database/packs.rs"]
mod packs;

#[path = "database/prediction_resolution.rs"]
mod prediction_resolution;

#[path = "database/predictions.rs"]
mod predictions;

#[path = "database/market.rs"]
mod market;

#[path = "database/trades.rs"]
mod trades;

#[path = "database/pricing.rs"]
mod pricing;

#[path = "database/cosmetics.rs"]
mod cosmetics;

#[path = "database/catalogue.rs"]
mod catalogue;
#[path = "database/catalogue_publication.rs"]
mod catalogue_publication;
#[path = "database/deck_face_cards.rs"]
mod deck_face_cards;
#[path = "database/deck_settings.rs"]
mod deck_settings;
#[path = "database/decks.rs"]
mod decks;
#[path = "database/profile_defaults.rs"]
mod profile_defaults;

#[path = "database/social.rs"]
mod social;

#[path = "database/social_commands.rs"]
mod social_commands;

#[path = "database/social_reads.rs"]
mod social_reads;

#[path = "database/social_read_ack.rs"]
mod social_read_ack;

#[path = "database/economy_commands.rs"]
mod economy_commands;

#[path = "database/exchange_reads.rs"]
mod exchange_reads;

#[path = "database/zero_upkeep_automation.rs"]
mod zero_upkeep_automation;

#[path = "database/event_lifecycle_integrity.rs"]
mod event_lifecycle_integrity;

#[path = "database/unified_supply_integrity.rs"]
mod unified_supply_integrity;

#[path = "database/cube_integrity.rs"]
mod cube_integrity;

#[path = "database/unified_event_integrity.rs"]
mod unified_event_integrity;

async fn connection() -> Result<Client, Box<dyn Error + Send + Sync>> {
    let address = std::env::var("SPELLWAKE_TEST_DATABASE_URL")?;
    // This harness intentionally refuses remote or credential-bearing connections.
    let base = "host=127.0.0.1 port=55439 user=postgres dbname=spellwake_application";
    let fresh_test_target = address
        .strip_prefix(&(base.to_owned() + "_test_"))
        .is_some_and(|suffix| {
            suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
    if address != base && !fresh_test_target {
        return Err("database test target must be the isolated local Postgres instance".into());
    }
    let (client, connection) = tokio_postgres::connect(&address, NoTls).await?;
    tokio::spawn(async move {
        if let Err(error) = connection.await {
            eprintln!("application test database connection failed: {error}");
        }
    });
    client.batch_execute("SET statement_timeout='10s'").await?;
    Ok(client)
}

/// Observe an actual competing SQL lock before releasing a test transaction.
async fn wait_for_database_lock(c: &Client, pid: i32) -> TestResult {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        if c.query_one("SELECT cardinality(pg_blocking_pids($1))>0", &[&pid])
            .await?
            .get::<_, bool>(0)
        {
            return Ok(());
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected actual SQL lock wait"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

async fn account(client: &Client) -> Result<(Uuid, Uuid), Box<dyn Error + Send + Sync>> {
    account_with_age(client, 0).await
}

// Historical fixture creation, not a production import or an age-changing command.
async fn account_with_age(
    client: &Client,
    age_seconds: i64,
) -> Result<(Uuid, Uuid), Box<dyn Error + Send + Sync>> {
    account_fixture(client, age_seconds, None).await
}

/// Optional owner identity exercises joins without assuming owner and account IDs coincide.
async fn account_fixture(
    client: &Client,
    age_seconds: i64,
    owner_id: Option<Uuid>,
) -> Result<(Uuid, Uuid), Box<dyn Error + Send + Sync>> {
    let account = Uuid::new_v4();
    let subject = Uuid::new_v4();
    let username = format!("test_{}", &account.simple().to_string()[..16]);
    client
        .execute("INSERT INTO auth.users(id) VALUES($1)", &[&subject])
        .await?;
    seed_auth_authority(client, subject).await?;
    client.execute("INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state) VALUES($1,$2,$3,'email_code',clock_timestamp()-($4::bigint*interval '1 second'),'active')", &[&account,&subject,&username,&age_seconds]).await?;
    client
        .execute(
            "INSERT INTO app.asset_owner(id,account_id,state) VALUES($1,$2,'active')",
            &[&owner_id.unwrap_or(account), &account],
        )
        .await?;
    Ok((account, subject))
}

/// Owner-only synthetic authority for unrelated domain/RLS fixtures.
async fn seed_auth_authority(
    client: &Client,
    subject: Uuid,
) -> Result<Uuid, Box<dyn Error + Send + Sync>> {
    let session = Uuid::new_v4();
    client
        .execute(
            "SELECT test_fixture.seed_auth_authority($1,$2)",
            &[&subject, &session],
        )
        .await?;
    Ok(session)
}

async fn in_open_transaction(client: &Client) -> Result<bool, tokio_postgres::Error> {
    if client
        .batch_execute("SAVEPOINT fixture_tx_probe")
        .await
        .is_ok()
    {
        client
            .batch_execute("RELEASE SAVEPOINT fixture_tx_probe")
            .await?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Seed 7+ days account age and 25 real matchmade Collection Play games against 10 distinct
/// human opponents (each with a committed `match_result` so no open obligations linger) so
/// `app.account_trade_restricted(actor)` evaluates to `false`.
async fn mature_account(client: &Client, actor: Uuid) -> TestResult {
    let in_tx = in_open_transaction(client).await?;
    let was_blocked_before: bool = client
        .query_one("SELECT app.account_game_retirement_blocked($1)", &[&actor])
        .await?
        .get(0);
    let needs_age: bool = client
        .query_one(
            "SELECT created_at > clock_timestamp() - interval '7 days 1 hour' FROM app.account WHERE id = $1",
            &[&actor],
        )
        .await?
        .get(0);
    if needs_age {
        if in_tx {
            let prev_role: String = client
                .query_one("SHOW session_replication_role", &[])
                .await?
                .get(0);
            client
                .batch_execute("SET LOCAL session_replication_role = 'replica'")
                .await?;
            client
                .execute(
                    "UPDATE app.account SET created_at = clock_timestamp() - interval '8 days' WHERE id = $1",
                    &[&actor],
                )
                .await?;
            client
                .batch_execute(&format!(
                    "SET LOCAL session_replication_role = '{prev_role}'"
                ))
                .await?;
        } else {
            client
                .batch_execute("BEGIN; SET LOCAL session_replication_role = 'replica';")
                .await?;
            client
                .execute(
                    "UPDATE app.account SET created_at = clock_timestamp() - interval '8 days' WHERE id = $1",
                    &[&actor],
                )
                .await?;
            client.batch_execute("COMMIT").await?;
        }
    }
    let format: Uuid = client
        .query_one(
            "INSERT INTO app.format(key, name) VALUES($1, 'Maturity Fixture Format') RETURNING id",
            &[&Uuid::new_v4().to_string()],
        )
        .await?
        .get(0);
    let legality: Uuid = client
        .query_one(
            "INSERT INTO app.legality_revision(source_ref, effective_at, imported_at) VALUES('fixture:mature-legality', clock_timestamp(), clock_timestamp()) RETURNING id",
            &[],
        )
        .await?
        .get(0);
    let mut cosmetics = Vec::with_capacity(3);
    for kind in ["back", "sleeve", "dice"] {
        let id: Uuid = client
            .query_one(
                "INSERT INTO app.cosmetic(kind, asset_ref, state, is_free) VALUES($1, 'fixture:mature', 'active', true) RETURNING id",
                &[&kind],
            )
            .await?
            .get(0);
        client
            .execute(
                "INSERT INTO app.cosmetic_grant(account_id, cosmetic_id, source_kind, state) VALUES($1, $2, 'free', 'active')",
                &[&actor, &id],
            )
            .await?;
        cosmetics.push(id);
    }
    let release_id: Uuid = client
        .query_one(
            "INSERT INTO app.qualified_release(release_ref, kernel_ref, rules_ref, program_manifest_ref, evidence_ref) VALUES($1, 'fixture', 'fixture', 'fixture', 'fixture') RETURNING id",
            &[&Uuid::new_v4().to_string()],
        )
        .await?
        .get(0);
    let config = serde_json::json!({
        "version": "matchmaking-profile-v1",
        "influence": "none",
        "planechase": false,
        "qualificationRef": format!("sha256:{}", "2".repeat(64)),
        "configurations": [
            {
                "key": "duel",
                "formatId": format,
                "seatCount": "2",
                "structure": "bo3",
                "teams": [null, null]
            }
        ]
    });
    let profile: Uuid = client
        .query_one(
            "INSERT INTO app.table_profile_revision(key, revision_ref, rules_ref, minimum_seats, seat_capacity, admission_qualification_ref, matchmaking_config) VALUES($1, 'fixture', 'fixture', 2, 2, 'fixture', $2) RETURNING id",
            &[&Uuid::new_v4().to_string(), &config],
        )
        .await?
        .get(0);
    let actor_deck: Uuid = client
        .query_one(
            "INSERT INTO app.deck(source_kind, account_id, mode, format_id, name, back_id, sleeve_id, dice_id) VALUES('account', $1, 'collection', $2, 'Maturity Deck', $3, $4, $5) RETURNING id",
            &[&actor, &format, &cosmetics[0], &cosmetics[1], &cosmetics[2]],
        )
        .await?
        .get(0);
    let actor_rev: Uuid = client
        .query_one(
            "INSERT INTO app.deck_revision(deck_id, revision_number, created_at, sealed_at) VALUES($1, 1, clock_timestamp(), clock_timestamp()) RETURNING id",
            &[&actor_deck],
        )
        .await?
        .get(0);
    for idx in 0..10_i32 {
        let (opp, _) = account(client).await?;
        let opp_deck: Uuid = client
            .query_one(
                "INSERT INTO app.deck(source_kind, account_id, mode, format_id, name, back_id, sleeve_id, dice_id) VALUES('account', $1, 'collection', $2, 'Opp Deck', $3, $4, $5) RETURNING id",
                &[&opp, &format, &cosmetics[0], &cosmetics[1], &cosmetics[2]],
            )
            .await?
            .get(0);
        let opp_rev: Uuid = client
            .query_one(
                "INSERT INTO app.deck_revision(deck_id, revision_number, created_at, sealed_at) VALUES($1, 1, clock_timestamp(), clock_timestamp()) RETURNING id",
                &[&opp_deck],
            )
            .await?
            .get(0);
        let a_alt = queue_intent_integrity::alternatives(profile, actor_rev, "duel", "0");
        let b_alt = queue_intent_integrity::alternatives(profile, opp_rev, "duel", "0");
        let a_entry: Uuid = queue_intent_integrity::enqueue(client, actor, &a_alt, Uuid::new_v4())
            .await?["data"]["resourceId"]
            .as_str()
            .unwrap()
            .parse()?;
        let b_entry: Uuid = queue_intent_integrity::enqueue(client, opp, &b_alt, Uuid::new_v4())
            .await?["data"]["resourceId"]
            .as_str()
            .unwrap()
            .parse()?;
        let selection = serde_json::json!({
            "profileId": profile,
            "configurationKey": "duel",
            "hostEntryId": a_entry,
            "humanSeats": [
                {"queueEntryId": a_entry, "seatIndex": "0"},
                {"queueEntryId": b_entry, "seatIndex": "1"}
            ],
            "aiSeats": []
        });
        let claimed: serde_json::Value = client
            .query_one(
                "SELECT app.claim_matchmaking($1, $2)",
                &[&selection, &Uuid::new_v4()],
            )
            .await?
            .get(0);
        assert_eq!(
            claimed["status"], "success",
            "mature_account claim failed: {claimed}"
        );
        let room_id: Uuid = claimed["data"]["resourceId"].as_str().unwrap().parse()?;
        let match_id = Uuid::new_v4();
        let games = if idx < 5 { 3_i64 } else { 2_i64 };
        if !in_tx {
            client.batch_execute("BEGIN").await?;
        }
        client
            .execute(
                "INSERT INTO app.command_receipt(principal_key, request_ref, scope, target_ref, payload_hash, state, result_ref, response_payload) VALUES('room-start:' || $1::uuid::text, $2::uuid::text, 'room_start_v1', $1::uuid::text, app.auth_json_hash('{}'::jsonb), 'accepted', $2::uuid::text, jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', $2::uuid::text)))",
                &[&room_id, &match_id],
            )
            .await?;
        client
            .execute(
                "INSERT INTO app.command_receipt(principal_key, request_ref, scope, target_ref, payload_hash, state, result_ref, response_payload) VALUES('admission:' || $1::uuid::text, $1::uuid::text, 'match_decks_v1', $1::uuid::text, app.auth_json_hash('{}'::jsonb), 'accepted', $1::uuid::text, jsonb_build_object('status', 'success', 'data', jsonb_build_object('releaseId', $2::uuid::text, 'qualificationRef', 'fixture:mature')))",
                &[&match_id, &release_id],
            )
            .await?;
        client
            .execute(
                "INSERT INTO app.match(id, room_id, format_id, profile_id, legality_revision_id, accepted_release_id, admission_qualification_ref, mode, competitive, structure, state, revision) VALUES($1, $2, $3, $4, $5, $6, 'fixture:mature', 'collection', false, 'bo3', 'completed', 1)",
                &[&match_id, &room_id, &format, &profile, &legality, &release_id],
            )
            .await?;
        client
            .execute(
                "UPDATE app.room SET state = 'started' WHERE id = $1",
                &[&room_id],
            )
            .await?;
        client
            .execute(
                "UPDATE app.queue_entry SET state = 'reserved', reserved_match_id = $1 WHERE claimed_room_id = $2",
                &[&match_id, &room_id],
            )
            .await?;
        let seat_a: Uuid = client
            .query_one(
                "INSERT INTO app.match_seat(match_id, account_id, seat_index, controller_kind) VALUES($1, $2, 0, 'human') RETURNING id",
                &[&match_id, &actor],
            )
            .await?
            .get(0);
        let seat_b: Uuid = client
            .query_one(
                "INSERT INTO app.match_seat(match_id, account_id, seat_index, controller_kind) VALUES($1, $2, 1, 'human') RETURNING id",
                &[&match_id, &opp],
            )
            .await?
            .get(0);
        client
            .execute(
                "UPDATE app.match_seat SET source_revision_id = $2, deck_snapshot_ref = 'fixture:mature-snapshot', deck_accepted_at = clock_timestamp() WHERE id = $1",
                &[&seat_a, &actor_rev],
            )
            .await?;
        client
            .execute(
                "UPDATE app.match_seat SET source_revision_id = $2, deck_snapshot_ref = 'fixture:mature-snapshot', deck_accepted_at = clock_timestamp() WHERE id = $1",
                &[&seat_b, &opp_rev],
            )
            .await?;
        let mut last_game_result = Uuid::nil();
        let mut game_ids = Vec::with_capacity(games as usize);
        let mut game_results = Vec::with_capacity(games as usize);
        for g_idx in 0..games {
            let game_id: Uuid = client
                .query_one(
                    "INSERT INTO app.game(match_id, game_index, state, accepted_revision) VALUES($1, $2::bigint, 'completed', 1) RETURNING id",
                    &[&match_id, &g_idx],
                )
                .await?
                .get(0);
            let ctx_id: Uuid = client
                .query_one(
                    "INSERT INTO app.game_context(game_id, release_id, profile_id, snapshot_ref, context_revision) VALUES($1, $2, $3, 'fixture:mature', 'fixture:mature') RETURNING id",
                    &[&game_id, &release_id, &profile],
                )
                .await?
                .get(0);
            let ev_id: Uuid = client
                .query_one(
                    "INSERT INTO app.game_event(game_id, context_id, sequence, accepted_revision, private_payload_ref) VALUES($1, $2, 0, 1, 'fixture:mature') RETURNING id",
                    &[&game_id, &ctx_id],
                )
                .await?
                .get(0);
            client
                .execute(
                    "INSERT INTO app.activity_consumer_cursor(game_id, consumer_key, initialized, last_sequence, revision) VALUES($1, 'quests-v1', false, 0, 0)",
                    &[&game_id],
                )
                .await?;
            client
                .execute(
                    "UPDATE app.activity_consumer_cursor SET initialized = true, last_sequence = 0, revision = 1 WHERE game_id = $1 AND consumer_key = 'quests-v1'",
                    &[&game_id],
                )
                .await?;
            client
                .execute(
                    "INSERT INTO app.game_participation(game_id, match_seat_id, account_id, own_turns, real_game, reason, completed_at, accepted_revision) VALUES($1, $2, $3, 3, true, 'fixture:mature', clock_timestamp() - interval '2 days', 1), ($1, $4, $5, 3, true, 'fixture:mature', clock_timestamp() - interval '2 days', 1)",
                    &[&game_id, &seat_a, &actor, &seat_b, &opp],
                )
                .await?;
            let gr_id: Uuid = client
                .query_one(
                    "INSERT INTO app.game_result(game_id, source_event_id, outcome, winners_ref, end_reason, winner_seat_ids) VALUES($1, $2, 'draw', 'fixture:mature', 'fixture:mature', '{}'::uuid[]) RETURNING id",
                    &[&game_id, &ev_id],
                )
                .await?
                .get(0);
            last_game_result = gr_id;
            game_ids.push(game_id);
            game_results.push(gr_id);
        }
        let match_result_id: Uuid = client
            .query_one(
                "INSERT INTO app.match_result(match_id, source_ref, outcome, winners_ref, committed_at, winner_seat_ids, final_game_ids, source_game_result_id) VALUES($1, $1::uuid::text, 'draw', 'fixture:mature', clock_timestamp(), '{}'::uuid[], $2, $3) RETURNING id",
                &[&match_id, &game_ids, &last_game_result],
            )
            .await?
            .get(0);
        for gr_id in game_results {
            let resp = if gr_id == last_game_result {
                serde_json::json!({"status": "success", "data": {"terminalResultId": match_result_id}})
            } else {
                serde_json::json!({"status": "success", "data": {}})
            };
            client
                .execute(
                    "INSERT INTO app.command_receipt(principal_key, request_ref, scope, target_ref, payload_hash, state, result_ref, normalized_source, response_payload) VALUES('match-lifecycle:' || $1::uuid::text, $2::uuid::text, 'game_outcome_v1', $2::uuid::text, app.auth_json_hash('{}'::jsonb), 'accepted', $2::uuid::text, jsonb_build_object('matchId', $1::uuid::text), $3)",
                    &[&match_id, &gr_id, &resp],
                )
                .await?;
        }
        if !in_tx {
            client.batch_execute("COMMIT").await?;
        }
    }
    assert!(
        !client
            .query_one("SELECT app.account_trade_restricted($1)", &[&actor])
            .await?
            .get::<_, bool>(0),
        "mature_account must satisfy Tier 2 maturity"
    );
    if !was_blocked_before {
        assert!(
            !client
                .query_one("SELECT app.account_game_retirement_blocked($1)", &[&actor])
                .await?
                .get::<_, bool>(0),
            "mature_account must leave zero retirement obligations"
        );
    }
    Ok(())
}

/// Temporarily use the original owner for fixture lookup, then restore the read role.
async fn set_auth_claims(client: &Client, subject: Uuid) -> TestResult {
    client.batch_execute("RESET ROLE").await?;
    let claims: serde_json::Value = client
        .query_one("SELECT test_fixture.claims_for_subject($1)", &[&subject])
        .await?
        .get(0);
    assert!(
        claims.is_object(),
        "fixture subject has no seeded authority"
    );
    client.batch_execute("SET ROLE authenticated").await?;
    client
        .query_one(
            "SELECT set_config('request.jwt.claims',$1,false)",
            &[&claims.to_string()],
        )
        .await?;
    Ok(())
}

async fn operation(client: &Client, account: Uuid) -> Result<Uuid, Box<dyn Error + Send + Sync>> {
    let id = Uuid::new_v4();
    client.execute("INSERT INTO app.ledger_operation(id,kind,source_ref,source_scope,actor_account_id,created_at,state) VALUES($1,'test',$1::uuid::text,'test',$2,clock_timestamp(),'pending')", &[&id,&account]).await?;
    Ok(id)
}

async fn fixture(client: &Client) -> Result<(Uuid, Uuid, Uuid), Box<dyn Error + Send + Sync>> {
    let (account, subject) = account(client).await?;
    let definition = Uuid::new_v4();
    client
        .execute(
            "INSERT INTO app.asset_definition(id,kind,currency_key) VALUES($1,'coin',$1::uuid::text)",
            &[&definition],
        )
        .await?;
    let row = client
        .query_one(
            "SELECT app.ensure_inventory($1,$2)",
            &[&account, &definition],
        )
        .await?;
    let asset: Uuid = row.get(0);
    let source = operation(client, account).await?;
    client.execute("INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) VALUES($1,$2,'credit',100,'test',$1::uuid::text)", &[&source,&asset]).await?;
    client
        .execute(
            "UPDATE app.ledger_operation SET state='committed' WHERE id=$1",
            &[&source],
        )
        .await?;
    Ok((account, subject, asset))
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn discord_announcement_access_visibility_and_delivery_receipts() -> TestResult {
    let client = connection().await?;
    client
        .batch_execute(include_str!("../supabase/tests/discord_announcements.sql"))
        .await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn native_milestone_activity_creator_frame_gate() -> TestResult {
    let client = connection().await?;
    client
        .batch_execute(include_str!(
            "../supabase/tests/native_milestone_activity.sql"
        ))
        .await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn combine_event_match_start_rpcs_contract_and_permissions() -> TestResult {
    let client = connection().await?;
    client
        .batch_execute(include_str!(
            "../supabase/tests/combine_event_match_start.sql"
        ))
        .await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn schema_permissions_and_exact_owned_quantities() -> TestResult {
    let client = connection().await?;
    let counts = client.query_one("SELECT (SELECT count(*) FROM pg_tables WHERE schemaname='app')::bigint,(SELECT count(*) FROM pg_views WHERE schemaname='app')::bigint", &[]).await?;
    assert_eq!(counts.get::<_, i64>(0), APPLICATION_TABLE_COUNT);
    assert_eq!(counts.get::<_, i64>(1), APPLICATION_VIEW_COUNT);
    let (owner, subject, asset) = fixture(&client).await?;
    let (_, other_subject) = account(&client).await?;
    client.batch_execute("SET ROLE authenticated").await?;
    set_auth_claims(&client, subject).await?;
    let row = client
        .query_one(
            "SELECT available::text FROM app.asset_availability WHERE inventory_asset_id=$1",
            &[&asset],
        )
        .await?;
    assert_eq!(row.get::<_, String>(0).parse::<Amount>()?, 100.into());
    assert!(
        client
            .execute(
                "UPDATE app.inventory_asset SET owned_quantity=1000 WHERE id=$1",
                &[&asset]
            )
            .await
            .is_err()
    );
    assert!(
        client
            .execute(
                "INSERT INTO app.asset_owner(account_id,state) VALUES($1,'active')",
                &[&owner]
            )
            .await
            .is_err()
    );
    set_auth_claims(&client, other_subject).await?;
    assert!(
        client
            .query("SELECT id FROM app.inventory_asset WHERE id=$1", &[&asset])
            .await?
            .is_empty()
    );
    client.batch_execute("RESET ROLE; SET ROLE anon").await?;
    assert!(
        client
            .query("SELECT * FROM app.coin_balance", &[])
            .await
            .is_err()
    );
    client
        .batch_execute("RESET ROLE; SET ROLE service_role")
        .await?;
    assert!(
        client
            .execute(
                "UPDATE app.inventory_asset SET owned_quantity=1000 WHERE id=$1",
                &[&asset]
            )
            .await
            .is_err()
    );
    client.batch_execute("RESET ROLE").await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn held_assets_cannot_be_spent_or_reserved_twice() -> TestResult {
    let mut client = connection().await?;
    let (owner, _, asset) = fixture(&client).await?;
    let reserve_operation = operation(&client, owner).await?;
    let first_hold = Uuid::new_v4();
    let second_hold = Uuid::new_v4();
    for hold in [first_hold, second_hold] {
        client.execute("INSERT INTO app.asset_hold(id,owner_id,purpose,commitment_ref,state,operation_id) VALUES($1,$2,'ante',$1::uuid::text,'held',$3)", &[&hold,&owner,&reserve_operation]).await?;
    }
    let first_transaction = client.transaction().await?;
    first_transaction
        .execute(
            "INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) VALUES($1,$2,80)",
            &[&first_hold, &asset],
        )
        .await?;
    let application_name = format!("hold-race-{}", Uuid::new_v4());
    let second_name = application_name.clone();
    let (ready, started) = tokio::sync::oneshot::channel();
    let waiting = tokio::spawn(async move {
        let second = connection().await?;
        second
            .query_one(
                "SELECT set_config('application_name',$1,false)",
                &[&second_name],
            )
            .await?;
        ready.send(()).map_err(|_| "race observer disappeared")?;
        let result = second
            .execute(
                "INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) VALUES($1,$2,80)",
                &[&second_hold, &asset],
            )
            .await;
        Ok::<_, Box<dyn Error + Send + Sync>>(result)
    });
    started.await?;
    // Prove the second backend is actually waiting on our lock, rather than merely running later.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        first_transaction
            .batch_execute("SELECT pg_stat_clear_snapshot()")
            .await?;
        let state = first_transaction.query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE application_name=$1 AND wait_event_type='Lock')",
            &[&application_name],
        ).await?;
        if state.get::<_, bool>(0) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "second reservation never reached the lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    first_transaction.commit().await?;
    let rejected = waiting.await??;
    assert_eq!(
        rejected.unwrap_err().code(),
        Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION)
    );
    let spending = operation(&client, owner).await?;
    let debit = client.execute("INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) VALUES($1,$2,'debit',21,'test',$1::uuid::text)", &[&spending,&asset]).await;
    assert_eq!(
        debit.unwrap_err().code(),
        Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION)
    );
    let row = client.query_one("SELECT owned::text,held::text,available::text FROM app.asset_availability WHERE inventory_asset_id=$1", &[&asset]).await?;
    assert_eq!(
        (
            row.get::<_, String>(0),
            row.get::<_, String>(1),
            row.get::<_, String>(2)
        ),
        ("100".into(), "80".into(), "20".into())
    );
    client
        .execute(
            "UPDATE app.asset_hold SET state='released' WHERE id=$1",
            &[&first_hold],
        )
        .await?;
    assert!(
        client
            .execute(
                "UPDATE app.asset_hold SET state='held' WHERE id=$1",
                &[&first_hold]
            )
            .await
            .is_err()
    );
    client.execute("INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) VALUES($1,$2,'debit',100,'test',$1::uuid::text)", &[&spending,&asset]).await?;
    client
        .execute(
            "UPDATE app.ledger_operation SET state='committed' WHERE id=$1",
            &[&spending],
        )
        .await?;
    assert!(
        client
            .execute(
                "DELETE FROM app.ledger_posting WHERE operation_id=$1",
                &[&spending]
            )
            .await
            .is_err()
    );
    assert!(
        client
            .execute(
                "UPDATE app.ledger_operation SET state='pending' WHERE id=$1",
                &[&spending]
            )
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn registration_is_source_unique_and_grants_no_starter_assets() -> TestResult {
    let client = connection().await?;
    let subject = Uuid::new_v4();
    client
        .execute("INSERT INTO auth.users(id) VALUES($1)", &[&subject])
        .await?;
    let session = seed_auth_authority(&client, subject).await?;
    let back = Uuid::new_v4();
    let sleeve = Uuid::new_v4();
    let dice = Uuid::new_v4();
    for (id, kind) in [(back, "back"), (sleeve, "sleeve"), (dice, "dice")] {
        client.execute("INSERT INTO app.cosmetic(id,kind,asset_ref,state,is_free) VALUES($1,$2,'test-only:free-cosmetic','active',true)", &[&id,&kind]).await?;
    }
    let extra_back = Uuid::new_v4();
    let extra_sleeve = Uuid::new_v4();
    for (id, kind) in [(extra_back, "back"), (extra_sleeve, "sleeve")] {
        client.execute("INSERT INTO app.cosmetic(id,kind,asset_ref,state,is_free) VALUES($1,$2,'test-only:unselected-free','active',true)", &[&id,&kind]).await?;
    }
    let username = format!("signup_{}", &subject.simple().to_string()[..16]);
    let first = connection().await?;
    let second = connection().await?;
    first.batch_execute("SET ROLE service_role").await?;
    second.batch_execute("SET ROLE service_role").await?;
    let sql = "SELECT app.register_account($1,$2,$3,$4,$5,$6)";
    let parameters: &[&(dyn tokio_postgres::types::ToSql + Sync)] =
        &[&subject, &session, &username, &back, &sleeve, &dice];
    let (left, right) = tokio::join!(
        first.query_one(sql, parameters),
        second.query_one(sql, parameters)
    );
    let id: Uuid = left?.get(0);
    assert_eq!(id, right?.get::<_, Uuid>(0));
    let holdings = client.query("SELECT d.kind,i.owned_quantity::text FROM app.inventory_asset i JOIN app.asset_owner o ON o.id=i.owner_id JOIN app.asset_definition d ON d.id=i.asset_definition_id WHERE o.account_id=$1", &[&id]).await?;
    assert_eq!(holdings.len(), 1);
    assert_eq!(holdings[0].get::<_, String>(0), "coin");
    assert_eq!(holdings[0].get::<_, String>(1), "4500");
    assert_eq!(client.query_one("SELECT count(*) FROM app.ledger_operation WHERE source_scope='signup' AND source_ref=$1", &[&id.to_string()]).await?.get::<_,i64>(0),1);
    // Assert this pre-existing catalogue snapshot, not fixtures other parallel tests add later.
    let known_free = vec![back, sleeve, dice, extra_back, extra_sleeve];
    assert_eq!(client.query_one("SELECT count(*) FROM app.cosmetic_grant WHERE account_id=$1 AND cosmetic_id=ANY($2) AND source_kind='free' AND state='active'", &[&id,&known_free]).await?.get::<_,i64>(0),5);
    let missing_session = Uuid::new_v4();
    assert_eq!(
        first
            .query_one(
                sql,
                &[&subject, &missing_session, &username, &back, &sleeve, &dice]
            )
            .await
            .unwrap_err()
            .code(),
        Some(&tokio_postgres::error::SqlState::INVALID_AUTHORIZATION_SPECIFICATION)
    );
    let removed_signature = first
        .query_one(
            "SELECT app.register_account($1::uuid,$2::text,'google'::text,$3::uuid,$4::uuid,$5::uuid)",
            &[&subject, &username, &back, &sleeve, &dice],
        )
        .await
        .unwrap_err();
    assert_eq!(
        removed_signature.code(),
        Some(&tokio_postgres::error::SqlState::UNDEFINED_FUNCTION)
    );
    client.batch_execute("SET ROLE authenticated").await?;
    let denied = client.query_one(sql, parameters).await.unwrap_err();
    assert_eq!(
        denied.code(),
        Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE)
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn skipped_duplicate_posting_has_no_balance_effect() -> TestResult {
    let client = connection().await?;
    let (owner, _, asset) = fixture(&client).await?;
    let operation = operation(&client, owner).await?;
    let posting = Uuid::new_v4();
    let sql = "INSERT INTO app.ledger_posting(id,operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) VALUES($1,$2,$3,'credit',100,'test',$2::uuid::text) ON CONFLICT(id) DO NOTHING";
    assert_eq!(
        client.execute(sql, &[&posting, &operation, &asset]).await?,
        1
    );
    assert_eq!(
        client.execute(sql, &[&posting, &operation, &asset]).await?,
        0
    );
    let row = client
        .query_one(
            "SELECT owned_quantity::text FROM app.inventory_asset WHERE id=$1",
            &[&asset],
        )
        .await?;
    assert_eq!(row.get::<_, String>(0), "200");
    assert_eq!(
        client
            .query_one(
                "SELECT sum(quantity)::text FROM app.ledger_posting WHERE inventory_asset_id=$1",
                &[&asset]
            )
            .await?
            .get::<_, String>(0),
        "200"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn stale_repeatable_read_reservation_must_retry() -> TestResult {
    let mut first = connection().await?;
    let (owner, _, asset) = fixture(&first).await?;
    let operation = operation(&first, owner).await?;
    let first_hold = Uuid::new_v4();
    let second_hold = Uuid::new_v4();
    for hold in [first_hold, second_hold] {
        first.execute("INSERT INTO app.asset_hold(id,owner_id,purpose,commitment_ref,state,operation_id) VALUES($1,$2,'ante',$1::uuid::text,'held',$3)",&[&hold,&owner,&operation]).await?;
    }
    let stale = first
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .start()
        .await?;
    assert_eq!(
        stale
            .query_one(
                "SELECT count(*) FROM app.hold_line WHERE inventory_asset_id=$1",
                &[&asset]
            )
            .await?
            .get::<_, i64>(0),
        0
    );
    let second = connection().await?;
    second
        .execute(
            "INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) VALUES($1,$2,80)",
            &[&second_hold, &asset],
        )
        .await?;
    let conflict = stale
        .execute(
            "INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) VALUES($1,$2,80)",
            &[&first_hold, &asset],
        )
        .await
        .unwrap_err();
    assert_eq!(
        conflict.code(),
        Some(&tokio_postgres::error::SqlState::T_R_SERIALIZATION_FAILURE)
    );
    stale.rollback().await?;
    assert_eq!(
        second
            .query_one(
                "SELECT available::text FROM app.asset_availability WHERE inventory_asset_id=$1",
                &[&asset]
            )
            .await?
            .get::<_, String>(0),
        "20"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn sql_rejects_fractional_quantities_and_future_helpers_are_private() -> TestResult {
    let client = connection().await?;
    let (owner, _, asset) = fixture(&client).await?;
    let operation = operation(&client, owner).await?;
    let fractional=client.execute("INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) VALUES($1,$2,'credit',1.5,'test',$1::uuid::text)",&[&operation,&asset]).await.unwrap_err();
    assert_eq!(
        fractional.code(),
        Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION)
    );
    assert_eq!(
        client
            .query_one(
                "SELECT owned_quantity::text FROM app.inventory_asset WHERE id=$1",
                &[&asset]
            )
            .await?
            .get::<_, String>(0),
        "100"
    );
    let name = format!("app.acl_probe_{}", Uuid::new_v4().simple());
    // Identifier consists only of a fixed prefix and generated UUID hex, never request text.
    client.batch_execute(&format!("CREATE FUNCTION {name}() RETURNS integer LANGUAGE sql SECURITY DEFINER SET search_path='' AS 'SELECT 1'" )).await?;
    let signature = format!("{name}()");
    for role in ["anon", "authenticated", "service_role"] {
        assert!(
            !client
                .query_one(
                    "SELECT has_function_privilege($1,$2,'EXECUTE')",
                    &[&role, &signature]
                )
                .await?
                .get::<_, bool>(0)
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires migrated isolated Postgres and SPELLWAKE_TEST_DATABASE_URL"]
async fn sql_maturity_uses_elapsed_time_across_dst_and_both_conditions() -> TestResult {
    let client = connection().await?;
    client
        .batch_execute("SET TIME ZONE 'America/New_York'")
        .await?;
    // Tier 2 maturity: 7 elapsed days (604800s across US DST fall-back on 2026-11-01), 25 games, 10 distinct opponents.
    let row = client
        .query_one(
            "SELECT app.trade_restricted('2026-10-26 12:00-04','2026-11-02 11:00-05',25),app.trade_restricted('2026-10-26 12:00-04','2026-11-02 10:59:59-05',25),app.trade_restricted('2026-10-26 12:00-04','2026-11-02 11:00-05',24),app.trade_restricted_v2('2026-10-26 12:00-04','2026-11-02 11:00-05',25,10),app.trade_restricted_v2('2026-10-26 12:00-04','2026-11-02 11:00-05',25,9)",
            &[],
        )
        .await?;
    assert!(!row.get::<_, bool>(0));
    assert!(row.get::<_, bool>(1));
    assert!(row.get::<_, bool>(2));
    assert!(!row.get::<_, bool>(3));
    assert!(row.get::<_, bool>(4));
    let dependency = client
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_rewrite r JOIN pg_depend d ON d.classid='pg_rewrite'::regclass AND d.objid=r.oid WHERE r.ev_class='app.account_qualifying_count'::regclass AND d.refobjid='app.trade_restricted_v2(timestamptz,timestamptz,numeric,numeric)'::regprocedure::oid)",
            &[],
        )
        .await?;
    assert!(
        dependency.get::<_, bool>(0),
        "view must use the tested elapsed-time v2 maturity policy"
    );
    Ok(())
}

#[path = "database/pack_shop.rs"]
mod pack_shop;

#[path = "database/prediction_commands.rs"]
mod prediction_commands;

#[path = "database/prediction_reads.rs"]
mod prediction_reads;

#[path = "database/prediction_publication.rs"]
mod prediction_publication;

#[path = "database/patreon_association.rs"]
mod patreon_association;

#[path = "database/patreon_intake.rs"]
mod patreon_intake;

#[path = "database/patreon_refresh.rs"]
mod patreon_refresh;

#[path = "database/supply_source_integrity.rs"]
mod supply_source_integrity;

#[path = "database/match_lifecycle_integrity.rs"]
mod match_lifecycle_integrity;

#[path = "database/rank_source_integrity.rs"]
mod rank_source_integrity;

#[path = "database/supply_ballot_integrity.rs"]
mod supply_ballot_integrity;

#[path = "database/quest_consumer_integrity.rs"]
mod quest_consumer_integrity;

#[path = "database/ai_ante_port_contracts.rs"]
mod ai_ante_port_contracts;
#[path = "database/ante_transaction_integrity.rs"]
mod ante_transaction_integrity;

#[path = "database/controller_rebind_integrity.rs"]
mod controller_rebind_integrity;

#[path = "database/retirement_cleanup_integrity.rs"]
mod retirement_cleanup_integrity;

#[path = "database/retirement_source_obligations_integrity.rs"]
mod retirement_source_obligations_integrity;

#[path = "database/retirement_minimization_integrity.rs"]
mod retirement_minimization_integrity;

#[path = "database/patreon_notification_processing_integrity.rs"]
mod patreon_notification_processing_integrity;

#[path = "database/game_message_integrity.rs"]
mod game_message_integrity;

#[path = "database/clock_bank_integrity.rs"]
mod clock_bank_integrity;

#[path = "database/bank_forfeit_integrity.rs"]
mod bank_forfeit_integrity;

#[path = "database/match_frontier_integrity.rs"]
mod match_frontier_integrity;

#[path = "database/native_creator_integrity.rs"]
mod native_creator_integrity;

#[path = "database/native_elimination_integrity.rs"]
mod native_elimination_integrity;

#[path = "database/between_deadline_integrity.rs"]
mod between_deadline_integrity;

#[path = "database/between_expiry_integrity.rs"]
mod between_expiry_integrity;

#[path = "database/between_deadline_recovery_integrity.rs"]
mod between_deadline_recovery_integrity;

#[path = "database/handoff_integrity.rs"]
mod handoff_integrity;

#[path = "database/scaled_reads.rs"]
mod scaled_reads;

#[path = "database/whole_access.rs"]
mod whole_access;

#[path = "database/import_commands.rs"]
mod import_commands;

#[path = "database/progression_reads.rs"]
mod progression_reads;

#[path = "database/room_command_recovery.rs"]
mod room_command_recovery;

#[path = "database/room_reads.rs"]
mod room_reads;

#[path = "database/room_configuration.rs"]
mod room_configuration;

#[path = "database/room_invitations.rs"]
mod room_invitations;

#[path = "database/named_room_invitations.rs"]
mod named_room_invitations;

#[path = "database/auth_after_wait.rs"]
mod auth_after_wait;

#[path = "database/matchmaking_api.rs"]
mod matchmaking_api;

#[path = "database/chat_notifications_api.rs"]
mod chat_notifications_api;

#[path = "database/profile_art_api.rs"]
mod profile_art_api;

#[path = "database/manual_ai_slot.rs"]
mod manual_ai_slot;

#[path = "database/human_foundation.rs"]
mod human_foundation;

#[path = "database/supply_port_contracts.rs"]
mod supply_port_contracts;

#[path = "database/controller_stop_paging.rs"]
mod controller_stop_paging;

#[path = "database/native_opening_context.rs"]
mod native_opening_context;

#[path = "database/native_source_reader.rs"]
mod native_source_reader;

#[path = "database/native_admission_source.rs"]
mod native_admission_source;

#[path = "database/native_foundation.rs"]
mod native_foundation;
