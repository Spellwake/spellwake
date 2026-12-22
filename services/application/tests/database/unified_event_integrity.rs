//! Live PostgreSQL integration tests for Phase 4: Unified Event & Lobby Backend
//! (`app.event`, `app.event_participant`, `app.event_prize_slot`, declarative
//! `app.table_profile_revision` matrix rules, 1-active-event cap, `trade_restricted`
//! host guardrails, AI bot seat accounting + bot eats prize, retired-account safe
//! forfeit at payout, 30-minute timeout sweep, and `read_my_active_session`).
use super::{TestResult, account, connection, mature_account, operation, set_auth_claims};
use serde_json::{Value, json};
use uuid::Uuid;

async fn credit_asset(
    c: &tokio_postgres::Client,
    actor: Uuid,
    asset_def: Uuid,
    amount: i64,
) -> TestResult {
    let owner: Uuid = c
        .query_one(
            "SELECT id FROM app.asset_owner WHERE account_id=$1 AND state='active'",
            &[&actor],
        )
        .await?
        .get(0);
    let inv: Uuid = c
        .query_one("SELECT app.ensure_inventory($1,$2)", &[&owner, &asset_def])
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

async fn seed_profile(
    c: &tokio_postgres::Client,
    entry_unit: &str,
    sides_per_match: Option<i16>,
    min_seats: i16,
    max_seats: i16,
    allows_multi_round: bool,
    supports_roi: bool,
) -> Result<Uuid, Box<dyn std::error::Error + Send + Sync>> {
    let key = format!("ev-prof-{}", Uuid::new_v4().simple());
    let id: Uuid = c
        .query_one(
            "INSERT INTO app.table_profile_revision( \
                key, revision_ref, rules_ref, minimum_seats, seat_capacity, \
                admission_qualification_ref, entry_unit, sides_per_match, \
                min_seats_per_match, max_seats_per_match, allows_multi_round, \
                supports_roi, engine_supported \
             ) VALUES($1,'v1','rules:v1',$2,$3,'qual:v1',$4,$5,$6,$7,$8,$9,true) RETURNING id",
            &[
                &key,
                &(min_seats as i64),
                &(max_seats as i64),
                &entry_unit,
                &sides_per_match,
                &min_seats,
                &max_seats,
                &allows_multi_round,
                &supports_roi,
            ],
        )
        .await?
        .get(0);
    Ok(id)
}

async fn seed_format(
    c: &tokio_postgres::Client,
) -> Result<Uuid, Box<dyn std::error::Error + Send + Sync>> {
    let key = format!("ev-fmt-{}", Uuid::new_v4().simple());
    let id: Uuid = c
        .query_one(
            "INSERT INTO app.format(key, name) VALUES($1, 'Unified Event Test Format') RETURNING id",
            &[&key],
        )
        .await?
        .get(0);
    Ok(id)
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn commander_and_2hg_lobbies_enforce_teams_caps_timeout_and_active_session() -> TestResult {
    let c = connection().await?;
    let (host, host_sub) = account(&c).await?;
    let (p2, p2_sub) = account(&c).await?;
    let (_spectator_host, spec_sub) = account(&c).await?;
    let fmt = seed_format(&c).await?;
    let ffa_prof = seed_profile(&c, "solo", None, 2, 6, true, true).await?;
    let thg_prof = seed_profile(&c, "team_2", Some(2), 4, 4, true, false).await?;

    // 1. Single-match 4p Commander lobby with RoI & active session resume.
    set_auth_claims(&c, host_sub).await?;
    let cmd_lobby: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "open",
                "visibility": "open",
                "title": "Friday Bracket 3 Commander",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": ffa_prof,
                "formatId": fmt,
                "commanderBracket": 3,
                "targetSeats": 4,
                "rangeOfInfluence": 1,
                "planechaseEnabled": true
            })],
        )
        .await?
        .get(0);
    assert_eq!(cmd_lobby["status"], "success", "{cmd_lobby}");
    let cmd_event_id = Uuid::parse_str(cmd_lobby["data"]["eventId"].as_str().unwrap())?;

    // Active session reports the lobby for boot-time resume.
    let session: Value = c
        .query_one("SELECT app.read_my_active_session()", &[])
        .await?
        .get(0);
    assert_eq!(session["status"], "success", "{session}");
    assert_eq!(
        session["data"]["activeSyncEvent"]["eventId"].as_str(),
        Some(cmd_event_id.to_string().as_str())
    );

    // 1-active-event cap blocks host from opening a second concurrent lobby.
    let second_fail: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "open",
                "title": "Duplicate Lobby",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": ffa_prof,
                "formatId": fmt,
                "targetSeats": 2
            })],
        )
        .await?
        .get(0);
    assert_eq!(second_fail["status"], "fail", "{second_fail}");
    c.batch_execute("RESET ROLE").await?;

    // Player 2 joins then leaves cleanly.
    set_auth_claims(&c, p2_sub).await?;
    let joined: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, NULL)",
            &[&cmd_event_id],
        )
        .await?
        .get(0);
    assert_eq!(joined["status"], "success", "{joined}");
    let left: Value = c
        .query_one("SELECT app.leave_event_lobby($1)", &[&cmd_event_id])
        .await?
        .get(0);
    assert_eq!(left["status"], "success", "{left}");
    c.batch_execute("RESET ROLE").await?;

    // Expire the Commander lobby past 30 minutes and verify auto-cancel sweep.
    c.execute(
        "UPDATE app.event SET lobby_expires_at = clock_timestamp() - interval '1 minute' WHERE id = $1",
        &[&cmd_event_id],
    )
    .await?;
    let swept: i32 = c
        .query_one("SELECT app.sweep_unified_event_lifecycle()", &[])
        .await?
        .get(0);
    assert!(swept >= 1);
    let state: String = c
        .query_one(
            "SELECT state FROM app.event WHERE id = $1",
            &[&cmd_event_id],
        )
        .await?
        .get(0);
    assert_eq!(state, "canceled");

    // 2. Non-playing spectator host 2HG lobby + 1-active-event cap on spectator host.
    set_auth_claims(&c, spec_sub).await?;
    let thg_lobby: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "open",
                "visibility": "open",
                "title": "2HG Broadcast Match",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": thg_prof,
                "formatId": fmt,
                "targetSeats": 4,
                "hostIsSpectator": true,
                "organizerZeroDelay": true
            })],
        )
        .await?
        .get(0);
    assert_eq!(thg_lobby["status"], "success", "{thg_lobby}");
    let thg_id = Uuid::parse_str(thg_lobby["data"]["eventId"].as_str().unwrap())?;

    // Spectator host cannot create or join another active event while hosting.
    let spec_dup: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "open",
                "title": "Second Spectator Lobby",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": thg_prof,
                "formatId": fmt,
                "targetSeats": 4,
                "hostIsSpectator": true
            })],
        )
        .await?
        .get(0);
    assert_eq!(spec_dup["status"], "fail", "{spec_dup}");
    c.batch_execute("RESET ROLE").await?;

    // Joining player-hosted 2HG without teamRef auto-assigns the first open team (team_a).
    set_auth_claims(&c, p2_sub).await?;
    let auto_team: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, NULL)",
            &[&thg_id],
        )
        .await?
        .get(0);
    assert_eq!(auto_team["status"], "success", "{auto_team}");
    let assigned_team: String = c
        .query_one(
            "SELECT team_ref FROM app.event_participant WHERE event_id=$1 AND account_id=$2",
            &[&thg_id, &p2],
        )
        .await?
        .get(0);
    assert_eq!(assigned_team, "team_a");
    c.batch_execute("RESET ROLE").await?;

    // 3. Enforce friends_only and invite_only visibility in join_event_lobby.
    let (friend_acc, friend_sub) = account(&c).await?;
    let (stranger_acc, stranger_sub) = account(&c).await?;
    let low = std::cmp::min(host, friend_acc);
    let high = std::cmp::max(host, friend_acc);
    c.execute(
        "INSERT INTO app.friendship(account_low_id, account_high_id, requested_by_id, state, accepted_at) \
         VALUES($1, $2, $3, 'accepted', clock_timestamp())",
        &[&low, &high, &host],
    )
    .await?;

    set_auth_claims(&c, host_sub).await?;
    let friends_ev: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "open",
                "visibility": "friends_only",
                "title": "Friends Only Commander",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": ffa_prof,
                "formatId": fmt,
                "targetSeats": 4
            })],
        )
        .await?
        .get(0);
    assert_eq!(friends_ev["status"], "success", "{friends_ev}");
    let friends_ev_id = Uuid::parse_str(friends_ev["data"]["eventId"].as_str().unwrap())?;
    c.batch_execute("RESET ROLE").await?;

    set_auth_claims(&c, stranger_sub).await?;
    let stranger_reject: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, NULL)",
            &[&friends_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(stranger_reject["status"], "fail", "{stranger_reject}");
    c.batch_execute("RESET ROLE").await?;

    set_auth_claims(&c, friend_sub).await?;
    let friend_join: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, NULL)",
            &[&friends_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(friend_join["status"], "success", "{friend_join}");
    c.batch_execute("RESET ROLE").await?;

    set_auth_claims(&c, host_sub).await?;
    let cancel_f: Value = c
        .query_one("SELECT app.cancel_event_lobby($1)", &[&friends_ev_id])
        .await?
        .get(0);
    assert_eq!(cancel_f["status"], "success", "{cancel_f}");

    let invite_ev: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "open",
                "visibility": "invite_only",
                "title": "Invite Only Pod",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": ffa_prof,
                "formatId": fmt,
                "targetSeats": 4
            })],
        )
        .await?
        .get(0);
    assert_eq!(invite_ev["status"], "success", "{invite_ev}");
    let invite_ev_id = Uuid::parse_str(invite_ev["data"]["eventId"].as_str().unwrap())?;
    let invite_code = invite_ev["data"]["inviteCode"].as_str().unwrap().to_owned();
    c.batch_execute("RESET ROLE").await?;

    let _ = stranger_acc;
    set_auth_claims(&c, stranger_sub).await?;
    let bad_code: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, 'wrongcode')",
            &[&invite_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(bad_code["status"], "fail", "{bad_code}");
    let good_code: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, $2)",
            &[&invite_ev_id, &invite_code],
        )
        .await?
        .get(0);
    assert_eq!(good_code["status"], "success", "{good_code}");
    c.batch_execute("RESET ROLE").await?;
    Ok(())
}

async fn start_for_payout(c: &tokio_postgres::Client, event: Uuid, host_sub: Uuid) -> TestResult {
    set_auth_claims(c, host_sub).await?;
    let intent: Value = c
        .query_one("SELECT app.start_event($1)", &[&event])
        .await?
        .get(0);
    assert_eq!(intent["status"], "success", "{intent}");
    assert_eq!(intent["data"]["state"], "preparing", "{intent}");
    c.batch_execute("RESET ROLE").await?;

    // Exercise the same accounting transition as start_room_match. The native
    // reservation itself is covered by player_collection_single_match.sql.
    let committed: Value = c
        .query_one(
            "SELECT app.commit_event_start(e, \
                (SELECT count(*)::integer FROM app.event_participant WHERE event_id=e.id AND NOT dropped), \
                p.entry_unit) FROM (SELECT * FROM app.event WHERE id=$1 AND state='lobby' FOR UPDATE) e \
             JOIN app.table_profile_revision p ON p.id=e.table_profile_revision_id",
            &[&event],
        )
        .await?
        .get(0);
    assert_eq!(committed["status"], "success", "{committed}");
    Ok(())
}

// Exercise the real ready transition, then advance the clock for payout tests.
async fn ready_for_payout(
    c: &tokio_postgres::Client,
    event: Uuid,
    format: Uuid,
    players: &[(Uuid, Uuid)],
) -> TestResult {
    c.batch_execute("RESET ROLE").await?;
    let key: String = c
        .query_one("SELECT key FROM app.format WHERE id=$1", &[&format])
        .await?
        .get(0);
    for &(account, subject) in players {
        let deck = super::event_lifecycle_integrity::create_deck_revision(c, account, &key).await?;
        set_auth_claims(c, subject).await?;
        let selected: Value = c
            .query_one("SELECT app.select_event_deck($1,$2)", &[&event, &deck])
            .await?
            .get(0);
        assert_eq!(selected["status"], "success", "{selected}");
        let ready: Value = c
            .query_one("SELECT app.set_event_ready($1,true)", &[&event])
            .await?
            .get(0);
        assert_eq!(ready["status"], "success", "{ready}");
        c.batch_execute("RESET ROLE").await?;
    }
    let changed = c
        .execute(
            "UPDATE app.event SET countdown_ends_at=clock_timestamp() \
             WHERE id=$1 AND countdown_ends_at IS NOT NULL",
            &[&event],
        )
        .await?;
    assert_eq!(changed, 1);
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn trade_restricted_host_rules_bot_eats_prize_and_retired_forfeit_payout() -> TestResult {
    let c = connection().await?;
    let (mature_host, mature_sub) = account(&c).await?;
    mature_account(&c, mature_host).await?;
    let (restricted_user, restricted_sub) = account(&c).await?;
    let (retiring_winner, retiring_sub) = account(&c).await?;

    let fmt = seed_format(&c).await?;
    super::event_lifecycle_integrity::seed_event_pool(&c, fmt).await?;
    let duel_prof = seed_profile(&c, "solo", Some(2), 2, 2, true, false).await?;

    c.execute(
        "INSERT INTO app.asset_definition(kind,currency_key) VALUES('coin','coin') ON CONFLICT(currency_key) DO NOTHING",
        &[],
    ).await?;
    let coin_def: Uuid = c
        .query_one(
            "SELECT id FROM app.asset_definition WHERE kind='coin' AND currency_key='coin'",
            &[],
        )
        .await?
        .get(0);
    let prize_card_def = super::pricing::product(&c, false).await?.cards[0];
    credit_asset(&c, mature_host, coin_def, 100_000).await?;
    credit_asset(&c, mature_host, prize_card_def, 4).await?;
    credit_asset(&c, restricted_user, coin_def, 50_000).await?;
    credit_asset(&c, restricted_user, prize_card_def, 2).await?;

    // 1. A new host can fund inventory prizes but cannot charge an extra entry fee.
    set_auth_claims(&c, restricted_sub).await?;
    let bad_fee: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "collection",
                "title": "Restricted Fee Event",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": duel_prof,
                "formatId": fmt,
                "targetSeats": 2,
                "hostExtraFeeCoins": "500"
            })],
        )
        .await?
        .get(0);
    assert_eq!(bad_fee["status"], "fail", "{bad_fee}");

    let prize_event: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "collection",
                "title": "Restricted Asset Prize Event",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": duel_prof,
                "formatId": fmt,
                "targetSeats": 2,
                "prizeSlots": [{
                    "targetRank": 1,
                    "sourceKind": "host_asset",
                    "assetDefinitionId": prize_card_def,
                    "quantity": 1
                }]
            })],
        )
        .await?
        .get(0);
    assert_eq!(prize_event["status"], "success", "{prize_event}");
    let id = Uuid::parse_str(prize_event["data"]["eventId"].as_str().unwrap())?;
    let canceled: Value = c
        .query_one("SELECT app.cancel_event_lobby($1)", &[&id])
        .await?
        .get(0);
    assert_eq!(canceled["status"], "success", "{canceled}");
    c.batch_execute("RESET ROLE").await?;

    // 2. Mature host creates Collection event with host_asset prize + AI bot -> Bot wins & eats prize!
    set_auth_claims(&c, mature_sub).await?;
    let bot_ev: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "collection",
                "title": "Bot Prize Test",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": duel_prof,
                "formatId": fmt,
                "targetSeats": 2,
                "allowAiBots": true,
                "prizeFeePerPlayerCoins": "200",
                "prizeSlots": [{
                    "targetRank": 1,
                    "sourceKind": "host_asset",
                    "assetDefinitionId": prize_card_def,
                    "quantity": 1
                }]
            })],
        )
        .await?
        .get(0);
    assert_eq!(bot_ev["status"], "success", "{bot_ev}");
    let bot_ev_id = Uuid::parse_str(bot_ev["data"]["eventId"].as_str().unwrap())?;
    let host_part_id = Uuid::parse_str(bot_ev["data"]["hostParticipantId"].as_str().unwrap())?;
    c.batch_execute("RESET ROLE").await?;

    // Seated host in Collection Play must have seat-0 entry_hold_id escrowing prizeFeePerPlayerCoins.
    let host_entry_hold: Option<Uuid> = c
        .query_one(
            "SELECT entry_hold_id FROM app.event_participant WHERE id = $1",
            &[&host_part_id],
        )
        .await?
        .get(0);
    assert!(
        host_entry_hold.is_some(),
        "expected seated host entry_hold_id for prizeFeePerPlayerCoins"
    );

    c.query_one("SELECT app.report_event_worker()", &[]).await?;
    set_auth_claims(&c, mature_sub).await?;
    let added_bot: Value = c
        .query_one(
            "SELECT app.add_event_ai_bot_seat($1, 'normal', NULL, NULL)",
            &[&bot_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(added_bot["status"], "success", "{added_bot}");
    assert_eq!(added_bot["data"]["hostHoldCoins"].as_str(), Some("200"));
    let bot_part_id = Uuid::parse_str(added_bot["data"]["participantId"].as_str().unwrap())?;

    ready_for_payout(&c, bot_ev_id, fmt, &[(mature_host, mature_sub)]).await?;
    start_for_payout(&c, bot_ev_id, mature_sub).await?;

    // Complete with AI bot as rank 1 -> prize disposition MUST be 'eaten_by_bot'.
    let payout: Value = c
        .query_one(
            "SELECT app.complete_event_payouts($1, $2)",
            &[
                &bot_ev_id,
                &json!([
                    { "participantId": bot_part_id, "finalRank": 1 },
                    { "participantId": host_part_id, "finalRank": 2 }
                ]),
            ],
        )
        .await?
        .get(0);
    assert_eq!(payout["status"], "success", "{payout}");
    let disp: String = c
        .query_one(
            "SELECT disposition FROM app.event_prize_slot WHERE event_id = $1",
            &[&bot_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(disp, "eaten_by_bot");

    // 3. trade_restricted user joins a mature host's event freely; retiring winner forfeits safely at payout.
    set_auth_claims(&c, mature_sub).await?;
    let ret_ev: Value = c
        .query_one(
            "SELECT app.create_event_lobby($1)",
            &[&json!({
                "playMode": "collection",
                "title": "Retire Safe Payout Event",
                "cardSource": "constructed",
                "tournamentStructure": "single_match",
                "tableProfileRevisionId": duel_prof,
                "formatId": fmt,
                "targetSeats": 2,
                "prizeSlots": [{
                    "targetRank": 1,
                    "sourceKind": "host_asset",
                    "assetDefinitionId": prize_card_def,
                    "quantity": 1
                }]
            })],
        )
        .await?
        .get(0);
    assert_eq!(ret_ev["status"], "success", "{ret_ev}");
    let ret_ev_id = Uuid::parse_str(ret_ev["data"]["eventId"].as_str().unwrap())?;
    let host_part2 = Uuid::parse_str(ret_ev["data"]["hostParticipantId"].as_str().unwrap())?;
    c.batch_execute("RESET ROLE").await?;

    // Restricted user can join and leave freely; retiring_winner joins and starts.
    set_auth_claims(&c, restricted_sub).await?;
    let r_join: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, NULL)",
            &[&ret_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(r_join["status"], "success", "{r_join}");
    let r_leave: Value = c
        .query_one("SELECT app.leave_event_lobby($1)", &[&ret_ev_id])
        .await?
        .get(0);
    assert_eq!(r_leave["status"], "success", "{r_leave}");
    c.batch_execute("RESET ROLE").await?;

    set_auth_claims(&c, retiring_sub).await?;
    let w_join: Value = c
        .query_one(
            "SELECT app.join_event_lobby($1, NULL, NULL, 0::smallint, NULL, NULL)",
            &[&ret_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(w_join["status"], "success", "{w_join}");
    let w_part_id = Uuid::parse_str(w_join["data"]["participantId"].as_str().unwrap())?;
    c.batch_execute("RESET ROLE").await?;

    ready_for_payout(
        &c,
        ret_ev_id,
        fmt,
        &[(mature_host, mature_sub), (retiring_winner, retiring_sub)],
    )
    .await?;
    start_for_payout(&c, ret_ev_id, mature_sub).await?;

    // Participant drops and retires their account via canonical deletion before payout completes.
    set_auth_claims(&c, retiring_sub).await?;
    let dropped: Value = c
        .query_one("SELECT app.drop_from_event($1)", &[&ret_ev_id])
        .await?
        .get(0);
    assert_eq!(dropped["status"], "success", "{dropped}");
    c.batch_execute("RESET ROLE").await?;

    assert_eq!(
        super::deletion::request(&c, retiring_winner, Uuid::new_v4()).await?["status"],
        "success"
    );
    let retired: Value = c
        .query_one("SELECT app.retire_account($1)", &[&retiring_winner])
        .await?
        .get(0);
    assert_eq!(retired["status"], "success", "{retired}");

    let ret_payout: Value = c
        .query_one(
            "SELECT app.complete_event_payouts($1, $2)",
            &[
                &ret_ev_id,
                &json!([
                    { "participantId": w_part_id, "finalRank": 1 },
                    { "participantId": host_part2, "finalRank": 2 }
                ]),
            ],
        )
        .await?
        .get(0);
    assert_eq!(ret_payout["status"], "success", "{ret_payout}");
    let ret_disp: String = c
        .query_one(
            "SELECT disposition FROM app.event_prize_slot WHERE event_id = $1",
            &[&ret_ev_id],
        )
        .await?
        .get(0);
    assert_eq!(ret_disp, "forfeited_retired");
    Ok(())
}
