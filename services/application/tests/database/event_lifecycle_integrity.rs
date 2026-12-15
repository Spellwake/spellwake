//! Live PostgreSQL integration tests for the Automated Collection Play Event
//! Lifecycle Runner, flexible Swiss/Limited pricing & seat caps, Commander
//! Bracket (3/4/5) registration enforcement, hold consumption/refunds, Swiss
//! round advancement, exact prize-pool payouts, and permanent trophies.
use super::{TestResult, account, connection, mature_account, operation};
use serde_json::Value;
use tokio_postgres::error::SqlState;
use uuid::Uuid;

async fn credit_coins(c: &tokio_postgres::Client, actor: Uuid, amount: i64) -> TestResult {
    let owner: Uuid = c
        .query_one(
            "SELECT id FROM app.asset_owner WHERE account_id=$1 AND state='active'",
            &[&actor],
        )
        .await?
        .get(0);
    c.execute(
        "INSERT INTO app.asset_definition(kind,currency_key) VALUES('coin','coin') ON CONFLICT(currency_key) DO NOTHING",
        &[],
    ).await?;
    let coin: Uuid = c
        .query_one(
            "SELECT id FROM app.asset_definition WHERE kind='coin' AND currency_key='coin'",
            &[],
        )
        .await?
        .get(0);
    let inv: Uuid = c
        .query_one("SELECT app.ensure_inventory($1,$2)", &[&owner, &coin])
        .await?
        .get(0);
    let op = operation(c, actor).await?;
    c.execute(
        "INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) \
         VALUES($1,$2,'credit',$3::bigint::numeric,'test_seed',$1::uuid::text)",
        &[&op, &inv, &amount],
    )
    .await?;
    c.execute(
        "UPDATE app.ledger_operation SET state='committed' WHERE id=$1",
        &[&op],
    )
    .await?;
    Ok(())
}

async fn coin_balance(
    c: &tokio_postgres::Client,
    actor: Uuid,
) -> Result<i64, Box<dyn std::error::Error + Send + Sync>> {
    let bal: i64 = c
        .query_one(
            "SELECT coalesce(i.owned_quantity::bigint, 0) \
             FROM app.asset_owner o \
             LEFT JOIN app.asset_definition d ON d.kind='coin' AND d.currency_key='coin' \
             LEFT JOIN app.inventory_asset i ON i.owner_id=o.id AND i.asset_definition_id=d.id \
             WHERE o.account_id=$1 AND o.state='active'",
            &[&actor],
        )
        .await?
        .get(0);
    Ok(bal)
}

pub(super) async fn seed_event_pool(c: &tokio_postgres::Client, format_id: Uuid) -> TestResult {
    let [back, sleeve, dice] = super::auth_admission::slots(c).await?;
    c.batch_execute(&format!(
        "DO $$
         DECLARE
           fmt uuid := '{format_id}';
           fmt_key text := (SELECT key FROM app.format WHERE id=fmt);
           legal uuid;
           expansion uuid;
           card uuid;
           printing uuid;
           deck uuid;
           revision uuid;
         BEGIN
           INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
             VALUES(gen_random_uuid()::text,now(),now()) RETURNING id INTO legal;
           INSERT INTO app.card_set(external_set_ref,name)
             VALUES(gen_random_uuid()::text,'Test event pool') RETURNING id INTO expansion;
           FOR i IN 1..(CASE WHEN fmt_key='commander' THEN 3 ELSE 1 END) LOOP
             INSERT INTO app.card_definition(oracle_ref,name,stage2_playable)
               VALUES(gen_random_uuid()::text,'Event fixture '||i,true) RETURNING id INTO card;
             INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,image_ref)
               VALUES(card,expansion,gen_random_uuid()::text,'rare','nonfoil','fixture') RETURNING id INTO printing;
             INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
               VALUES(card,fmt,legal,'legal');
             INSERT INTO app.deck(source_kind,system_pool_ref,source_manifest_ref,mode,format_id,name,back_id,sleeve_id,dice_id)
               VALUES ('system_pool','pool:'||gen_random_uuid(),'manifest:'||gen_random_uuid(),
                      'open',fmt,'Scheduled bot '||i,'{back}','{sleeve}','{dice}') RETURNING id INTO deck;
             INSERT INTO app.deck_revision(deck_id,revision_number,created_at)
               VALUES(deck,1,now()) RETURNING id INTO revision;
             INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
               VALUES(revision,card,printing,CASE WHEN fmt_key='commander' THEN 'commander' ELSE 'main' END,
                      CASE WHEN fmt_key='commander' THEN 1 ELSE 60 END);
             UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=revision;
             UPDATE app.deck AS d SET current_revision_id=revision WHERE d.id=deck;
             INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,
                                                  stage2_verified,active,legality_revision_id,commander_bracket)
               VALUES(deck,fmt_key,'curated_seed','src:'||deck,'competitive',true,true,legal,
                      CASE WHEN fmt_key='commander' THEN 3 END);
           END LOOP;
         END $$",
    ))
    .await?;
    Ok(())
}

pub(super) async fn create_deck_revision(
    c: &tokio_postgres::Client,
    actor: Uuid,
    format_key: &str,
) -> Result<Uuid, Box<dyn std::error::Error + Send + Sync>> {
    let format_id: Uuid = c
        .query_one("SELECT id FROM app.format WHERE key=$1", &[&format_key])
        .await?
        .get(0);
    let deck_id = Uuid::new_v4();
    let rev_id = Uuid::new_v4();
    let [back, sleeve, dice] = super::auth_admission::slots(c).await?;
    for cosmetic in [back, sleeve, dice] {
        c.execute(
            "INSERT INTO app.cosmetic_grant(account_id,cosmetic_id,source_kind,state) VALUES($1,$2,'free','active')",
            &[&actor, &cosmetic],
        )
        .await?;
    }
    let name = format!("Test Deck {}", &deck_id.simple().to_string()[..8]);
    let in_transaction = super::in_open_transaction(c).await?;
    if !in_transaction {
        c.batch_execute("BEGIN").await?;
    }
    c.execute(
        "INSERT INTO app.deck(id,account_id,source_kind,format_id,mode,name,back_id,sleeve_id,dice_id) VALUES($1,$2,'account',$3,'collection',$4,$5,$6,$7)",
        &[&deck_id, &actor, &format_id, &name, &back, &sleeve, &dice],
    )
    .await?;
    c.execute(
        "INSERT INTO app.deck_revision(id,deck_id,revision_number,created_at) VALUES($1,$2,1,clock_timestamp())",
        &[&rev_id, &deck_id],
    )
    .await?;
    if format_key.starts_with("ev-fmt-") {
        // The payout test uses its own format and a complete constructed list.
        let inserted = c
            .execute(
                "INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
             SELECT $1,e.definition_id,e.printing_id,e.section,e.quantity
             FROM app.deck d JOIN app.deck_entry e ON d.current_revision_id=e.revision_id
             WHERE d.format_id=$2 AND d.source_kind='system_pool'",
                &[&rev_id, &format_id],
            )
            .await?;
        assert_eq!(inserted, 1);
    }
    c.execute(
        "UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=$1",
        &[&rev_id],
    )
    .await?;
    c.execute(
        "UPDATE app.deck SET current_revision_id=$1 WHERE id=$2",
        &[&rev_id, &deck_id],
    )
    .await?;
    if !in_transaction {
        c.batch_execute("COMMIT").await?;
    }
    Ok(rev_id)
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres with a qualified Collection Commander bracket 3 pool"]
async fn scheduled_commander_bracket_event_opens_enforces_bracket_and_fills_to_minimum()
-> TestResult {
    let c = connection().await?;

    // Unprivileged roles cannot invoke internal lifecycle sweepers directly.
    for role in ["anon", "authenticated"] {
        c.batch_execute(&format!("SET ROLE {role}")).await?;
        assert_eq!(
            c.query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
                .await
                .unwrap_err()
                .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        c.batch_execute("RESET ROLE").await?;
    }

    let occ_key = format!("test-cmdr-b3:{}", Uuid::new_v4().simple());
    let occ_id: Uuid = c
        .query_one(
            "INSERT INTO app.collection_scheduled_occurrence ( \
                idempotency_key, event_kind, title, format_key, starts_at, \
                flight_label, commander_bracket, entry_coins, burn_coins, \
                min_players, max_players, trophy_title \
             ) VALUES ( \
                $1, 'commander_bracket_showcase', 'Sunday Commander Bracket 3 Tournament', \
                'commander', clock_timestamp() + interval '15 minutes', \
                'Bracket 3', 3, 750, 100, 4, 64, 'Commander Bracket 3 Champion' \
             ) RETURNING id",
            &[&occ_key],
        )
        .await?
        .get(0);

    // Stage 1: sweep opens the occurrence into a playable swiss_tournament with flexible pricing & bracket 3.
    let open_res: Value = c
        .query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?
        .get(0);
    assert!(open_res["opened"].as_i64().unwrap_or(0) >= 1, "{open_res}");

    let row = c
        .query_one(
            "SELECT state, swiss_tournament_id FROM app.collection_scheduled_occurrence WHERE id=$1",
            &[&occ_id],
        )
        .await?;
    let (occ_state, swiss_id): (String, Option<Uuid>) = (row.get(0), row.get(1));
    assert_eq!(occ_state, "open");
    let swiss_id = swiss_id.expect("expected materialized swiss_tournament_id");

    let row = c
        .query_one(
            "SELECT entry_coins::bigint, burn_coins::bigint, commander_bracket \
             FROM app.swiss_tournament WHERE id=$1",
            &[&swiss_id],
        )
        .await?;
    let (t_entry, t_burn, t_bracket): (i64, i64, Option<i16>) =
        (row.get(0), row.get(1), row.get(2));
    assert_eq!(t_entry, 750);
    assert_eq!(t_burn, 100);
    assert_eq!(t_bracket, Some(3));

    // Create 2 mature accounts: p1 has a Bracket 3 deck, p2 has a Bracket 5 (cEDH) deck.
    let (p1, _) = account(&c).await?;
    let (p2, _) = account(&c).await?;
    mature_account(&c, p1).await?;
    mature_account(&c, p2).await?;
    credit_coins(&c, p1, 2_000).await?;
    credit_coins(&c, p2, 2_000).await?;

    let p1_rev = create_deck_revision(&c, p1, "commander").await?;
    let p2_rev = create_deck_revision(&c, p2, "commander").await?;

    c.query_one(
        "SELECT app.upsert_deck_bracket_assessment($1,$2,NULL,3::smallint,3::smallint,'floor_only',1,false,'{}'::text[],NULL,'test-v1')",
        &[&p1_rev, &p1],
    )
    .await?;
    c.query_one(
        "SELECT app.upsert_deck_bracket_assessment($1,$2,NULL,5::smallint,5::smallint,'floor_only',6,false,'{}'::text[],NULL,'test-v1')",
        &[&p2_rev, &p2],
    )
    .await?;

    // Bracket 5 deck is rejected from Bracket 3 tournament with a clear fail reason.
    let req_p2 = Uuid::new_v4();
    let reg_p2: Value = c
        .query_one(
            "SELECT app.register_swiss_tournament($1,$2,$3,$4)",
            &[&p2, &swiss_id, &p2_rev, &req_p2],
        )
        .await?
        .get(0);
    assert_eq!(reg_p2["status"], "fail", "{reg_p2}");
    assert!(
        reg_p2["data"]["bracket"]
            .as_str()
            .unwrap_or("")
            .contains("Bracket 3"),
        "{reg_p2}"
    );

    // Bracket 3 deck registers cleanly and places a 750-coin hold.
    let req_p1 = Uuid::new_v4();
    let reg_p1: Value = c
        .query_one(
            "SELECT app.register_swiss_tournament($1,$2,$3,$4)",
            &[&p1, &swiss_id, &p1_rev, &req_p1],
        )
        .await?
        .get(0);
    assert_eq!(reg_p1["status"], "success", "{reg_p1}");

    // Scheduled fill draws three distinct, sealed decks from the published pool.
    let format = c
        .query_one("SELECT id FROM app.format WHERE key='commander'", &[])
        .await?
        .get(0);
    seed_event_pool(&c, format).await?;

    // Move starts_at into the past with 1 ready human (< min_players = 4) -> backfills remaining
    // minimum seats with System Advanced AI bots, consumes the entry hold, and starts immediately.
    c.execute(
        "UPDATE app.collection_scheduled_occurrence SET starts_at = clock_timestamp() - interval '31 minutes' WHERE id=$1",
        &[&occ_id],
    )
    .await?;
    let start_res: Value = c
        .query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?
        .get(0);
    assert!(
        start_res["started"].as_i64().unwrap_or(0) >= 1,
        "{start_res}"
    );
    assert!(
        start_res["startedWithAiFill"].as_i64().unwrap_or(0) >= 1,
        "{start_res}"
    );
    assert!(
        start_res["totalSystemAiBotsFilled"].as_i64().unwrap_or(0) >= 3,
        "{start_res}"
    );

    let final_occ_state: String = c
        .query_one(
            "SELECT state FROM app.collection_scheduled_occurrence WHERE id=$1",
            &[&occ_id],
        )
        .await?
        .get(0);
    let ai_fill_count: i16 = c
        .query_one(
            "SELECT system_ai_fill_count FROM app.collection_scheduled_occurrence WHERE id=$1",
            &[&occ_id],
        )
        .await?
        .get(0);
    let hold_state: String = c
        .query_one(
            "SELECT h.state FROM app.swiss_registration r JOIN app.asset_hold h ON h.id=r.entry_hold_id \
             WHERE r.tournament_id=$1 AND r.account_id=$2",
            &[&swiss_id, &p1],
        )
        .await?
        .get(0);
    assert!(
        matches!(
            final_occ_state.as_str(),
            "running" | "started" | "completed"
        ),
        "expected running/started/completed, got {final_occ_state}"
    );
    assert_eq!(ai_fill_count, 3);
    assert_eq!(hold_state, "consumed");
    assert_eq!(coin_balance(&c, p1).await?, 1_250);

    // A separate scheduled occurrence with 0 humans MUST cancel (never fill an empty event with AI).
    let empty_key = format!("test-cmd-empty:{}", Uuid::new_v4().simple());
    let empty_occ_id: Uuid = c
        .query_one(
            "INSERT INTO app.collection_scheduled_occurrence ( \
                idempotency_key, event_kind, title, format_key, commander_bracket, starts_at, \
                entry_coins, burn_coins, min_players, max_players \
             ) VALUES ( \
                $1, 'commander_bracket_showcase', 'Empty Commander Showcase', 'commander', 3, \
                clock_timestamp() + interval '10 minutes', 750, 100, 4, 8 \
             ) RETURNING id",
            &[&empty_key],
        )
        .await?
        .get(0);
    c.query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?;
    c.execute(
        "UPDATE app.collection_scheduled_occurrence SET starts_at = clock_timestamp() - interval '1 minute' WHERE id=$1",
        &[&empty_occ_id],
    )
    .await?;
    let empty_cancel: Value = c
        .query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?
        .get(0);
    assert!(
        empty_cancel["canceled"].as_i64().unwrap_or(0) >= 1,
        "{empty_cancel}"
    );
    let empty_state: (String, bool) = {
        let row = c
            .query_one(
                "SELECT state, canceled_zero_humans FROM app.collection_scheduled_occurrence WHERE id=$1",
                &[&empty_occ_id],
            )
            .await?;
        (row.get(0), row.get(1))
    };
    assert_eq!(empty_state, ("canceled".to_string(), true));
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn scheduled_swiss_event_launches_consumes_holds_advances_rounds_pays_exact_pool_and_awards_trophy()
-> TestResult {
    let c = connection().await?;

    let occ_key = format!("test-premodern:{}", Uuid::new_v4().simple());
    let occ_id: Uuid = c
        .query_one(
            "INSERT INTO app.collection_scheduled_occurrence ( \
                idempotency_key, event_kind, title, format_key, starts_at, \
                flight_label, entry_coins, burn_coins, \
                min_players, max_players, trophy_title \
             ) VALUES ( \
                $1, 'weekly_swiss', 'Wednesday Premodern Weekly Swiss', \
                'premodern', clock_timestamp() + interval '10 minutes', \
                'Europe Prime', 400, 100, 4, 64, 'Wednesday Premodern Champion' \
             ) RETURNING id",
            &[&occ_key],
        )
        .await?
        .get(0);

    // Stage 1: Open registration.
    c.query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?;
    let swiss_id: Uuid = c
        .query_one(
            "SELECT swiss_tournament_id FROM app.collection_scheduled_occurrence WHERE id=$1",
            &[&occ_id],
        )
        .await?
        .get(0);

    // Enroll 4 mature players with 1,000 coins each.
    let mut players = Vec::new();
    for _ in 0..4 {
        let (acc, _) = account(&c).await?;
        mature_account(&c, acc).await?;
        credit_coins(&c, acc, 1_000).await?;
        let rev = create_deck_revision(&c, acc, "premodern").await?;
        let req = Uuid::new_v4();
        let res: Value = c
            .query_one(
                "SELECT app.register_swiss_tournament($1,$2,$3,$4)",
                &[&acc, &swiss_id, &rev, &req],
            )
            .await?
            .get(0);
        assert_eq!(res["status"], "success", "{res}");
        players.push(acc);
    }

    // Stage 2: Reach starts_at -> consumes holds, debits 400 coins each, starts Round 1 (2 rounds for 4p).
    c.execute(
        "UPDATE app.collection_scheduled_occurrence SET starts_at = clock_timestamp() - interval '1 minute' WHERE id=$1",
        &[&occ_id],
    )
    .await?;
    let start_res: Value = c
        .query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?
        .get(0);
    assert!(
        start_res["started"].as_i64().unwrap_or(0) >= 1,
        "{start_res}"
    );

    for &acc in &players {
        assert_eq!(coin_balance(&c, acc).await?, 600);
    }
    let consumed_holds: i64 = c
        .query_one(
            "SELECT count(*) FROM app.swiss_registration r JOIN app.asset_hold h ON h.id=r.entry_hold_id \
             WHERE r.tournament_id=$1 AND h.state='consumed'",
            &[&swiss_id],
        )
        .await?
        .get(0);
    assert_eq!(consumed_holds, 4);

    let r1_pairings: Vec<(Uuid, Uuid, Option<Uuid>)> = c
        .query(
            "SELECT id, seat_a_registration_id, seat_b_registration_id \
             FROM app.swiss_pairing WHERE tournament_id=$1 AND round_number=1 ORDER BY table_number",
            &[&swiss_id],
        )
        .await?
        .into_iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect();
    assert_eq!(r1_pairings.len(), 2);

    // Report Round 1: seat_a wins each table 2-0.
    for (pid, seat_a, seat_b) in &r1_pairings {
        c.execute(
            "UPDATE app.swiss_pairing SET winner_registration_id=$1, a_game_wins=2, b_game_wins=0, state='reported' WHERE id=$2",
            &[seat_a, pid],
        )
        .await?;
        c.execute(
            "UPDATE app.swiss_registration SET match_points=match_points+3, matches_played=matches_played+1, game_wins=game_wins+2 WHERE id=$1",
            &[seat_a],
        )
        .await?;
        if let Some(sb) = seat_b {
            c.execute(
                "UPDATE app.swiss_registration SET matches_played=matches_played+1, game_losses=game_losses+2 WHERE id=$1",
                &[sb],
            )
            .await?;
        }
    }

    // Stage 3a: Advance to Round 2.
    let adv_res: Value = c
        .query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?
        .get(0);
    assert!(adv_res["advanced"].as_i64().unwrap_or(0) >= 1, "{adv_res}");

    let r2_pairings: Vec<(Uuid, Uuid, Option<Uuid>)> = c
        .query(
            "SELECT id, seat_a_registration_id, seat_b_registration_id \
             FROM app.swiss_pairing WHERE tournament_id=$1 AND round_number=2 ORDER BY table_number",
            &[&swiss_id],
        )
        .await?
        .into_iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect();
    assert_eq!(r2_pairings.len(), 2);

    // Report Round 2: seat_a wins each table 2-0.
    for (pid, seat_a, seat_b) in &r2_pairings {
        c.execute(
            "UPDATE app.swiss_pairing SET winner_registration_id=$1, a_game_wins=2, b_game_wins=0, state='reported' WHERE id=$2",
            &[seat_a, pid],
        )
        .await?;
        c.execute(
            "UPDATE app.swiss_registration SET match_points=match_points+3, matches_played=matches_played+1, game_wins=game_wins+2 WHERE id=$1",
            &[seat_a],
        )
        .await?;
        if let Some(sb) = seat_b {
            c.execute(
                "UPDATE app.swiss_registration SET matches_played=matches_played+1, game_losses=game_losses+2 WHERE id=$1",
                &[sb],
            )
            .await?;
        }
    }

    // Stage 3b: Finalize tournament -> exact net prize pool (4 * 300 = 1200) paid + trophy awarded.
    let done_res: Value = c
        .query_one("SELECT app.sweep_collection_event_lifecycle(120)", &[])
        .await?
        .get(0);
    assert!(
        done_res["completed"].as_i64().unwrap_or(0) >= 1,
        "{done_res}"
    );

    let row = c
        .query_one(
            "SELECT t.state, o.state \
             FROM app.swiss_tournament t \
             JOIN app.collection_scheduled_occurrence o ON o.swiss_tournament_id=t.id \
             WHERE t.id=$1",
            &[&swiss_id],
        )
        .await?;
    let (t_state, occ_state): (String, String) = (row.get(0), row.get(1));
    assert_eq!(t_state, "completed");
    assert_eq!(occ_state, "completed");

    let total_paid: i64 = c
        .query_one(
            "SELECT coalesce(sum(payout_coins)::bigint, 0) FROM app.swiss_registration WHERE tournament_id=$1",
            &[&swiss_id],
        )
        .await?
        .get(0);
    assert_eq!(total_paid, 1_200);

    let trophies: i64 = c
        .query_one(
            "SELECT count(*) FROM app.event_trophy WHERE source_event_id=$1 AND title='Wednesday Premodern Champion'",
            &[&swiss_id],
        )
        .await?
        .get(0);
    assert!(trophies >= 1);
    Ok(())
}
