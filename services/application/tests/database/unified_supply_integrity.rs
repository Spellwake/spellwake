//! Live PostgreSQL integration tests for Phase 1: Single Unified Supply System
//! (`app.set_supply_pool` + `app.sealed_product` + `app.buy_sealed_product` +
//! escrow-gated `app.event_supply_reservation` with Smooth V2 off-the-shelf pricing,
//! per-event caps, expiry sweep, and RLS isolation).
use super::{TestResult, account, connection, operation, set_auth_claims};
use serde_json::{Value, json};
use spellwake_application::packs::PackOutcome;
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

async fn create_coin_hold(
    c: &tokio_postgres::Client,
    actor: Uuid,
    amount: i64,
    ref_key: &str,
) -> Result<Uuid, Box<dyn std::error::Error + Send + Sync>> {
    let owner: Uuid = c
        .query_one(
            "SELECT id FROM app.asset_owner WHERE account_id=$1 AND state='active'",
            &[&actor],
        )
        .await?
        .get(0);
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
    let hold: Uuid = c
        .query_one(
            "INSERT INTO app.asset_hold(owner_id,purpose,commitment_ref,state,operation_id) \
             VALUES($1,'event_entry',$2,'held',$3) RETURNING id",
            &[&owner, &ref_key, &op],
        )
        .await?
        .get(0);
    c.execute(
        "INSERT INTO app.hold_line(hold_id,inventory_asset_id,quantity) VALUES($1,$2,$3::bigint::numeric)",
        &[&hold, &inv, &amount],
    )
    .await?;
    c.execute(
        "UPDATE app.ledger_operation SET state='committed' WHERE id=$1",
        &[&op],
    )
    .await?;
    Ok(hold)
}

async fn play_booster(
    c: &tokio_postgres::Client,
) -> Result<(String, Uuid), Box<dyn std::error::Error + Send + Sync>> {
    let set_code = format!(
        "U{}",
        Uuid::new_v4().simple().to_string()[..5].to_uppercase()
    );
    let sku_key = format!("sku-play-{}", Uuid::new_v4().simple());
    let sp_id: Uuid = c
        .query_one(
            "INSERT INTO app.sealed_product ( \
                sku_key, set_code, title, product_line, physical_model_kind, \
                legality_scope, pack_count, card_count, is_container, \
                msrp_usd_cents, base_price_coins, pack_equivalent_units, recipe_json, active \
             ) VALUES ( \
                $1, $2, 'Test Play Booster', 'play_booster', 'booster_pack', \
                'tournament_legal', 1, 14, false, 549, 1000, 1, '[{\"kind\":\"fixed_set\",\"title\":\"Test Play Booster\"}]'::jsonb, true \
             ) RETURNING id",
            &[&sku_key, &set_code],
        )
        .await?
        .get(0);

    Ok((set_code, sp_id))
}

async fn sync_booster(c: &tokio_postgres::Client, id: Uuid) -> TestResult {
    let printing: Uuid = c.query_one(
        "WITH s AS (INSERT INTO app.card_set(external_set_ref,name)
           VALUES(gen_random_uuid()::text,'Booster set') RETURNING id),
         d AS (INSERT INTO app.card_definition(oracle_ref,name)
           VALUES(gen_random_uuid()::text,'Booster card') RETURNING id)
         INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,image_ref)
         SELECT d.id,s.id,gen_random_uuid()::text,'common','nonfoil','fixture' FROM d,s RETURNING id",
        &[],
    ).await?.get(0);
    let payload = json!({
        "sealedProductId": id,
        "boosterConfig": {"variants": [{"weight": 1, "slots": [{"sheetKey":"common","count":14}]}]},
        "sheets": [{"sheetKey":"common","entries":[{"printingId":printing,"weight":1}],
                    "totalWeight":1,"allowDuplicates":true}]
    });
    c.query_one(
        "SELECT app.upsert_sealed_product_collation($1)",
        &[&payload],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn sealed_supply_and_owned_openings_require_the_same_complete_collation() -> TestResult {
    let c = connection().await?;
    let (buyer, subject) = account(&c).await?;
    credit_coins(&c, buyer, 100_000).await?;
    let (code, id) = play_booster(&c).await?;
    let publish = "SELECT app.publish_set_supply_pool($1,100,100,10000,100,'quarterly',$2)";
    let release = Uuid::new_v4().to_string();
    let rejected: Value = c.query_one(publish, &[&code, &release]).await?.get(0);
    assert_eq!(rejected["status"], "fail");
    sync_booster(&c, id).await?;
    let published: Value = c.query_one(publish, &[&code, &release]).await?.get(0);
    let pool = Uuid::parse_str(published["data"]["poolId"].as_str().unwrap())?;
    let buy = "SELECT app.buy_sealed_product($1,$2,$3,1,'100000',$4)";
    let purchase = Uuid::new_v4();
    let paid: Value = c
        .query_one(buy, &[&buyer, &pool, &id, &purchase])
        .await?
        .get(0);
    assert_eq!(paid["status"], "success", "{paid}");
    let inv: Uuid = c.query_one(
        "SELECT i.id FROM app.inventory_asset i JOIN app.asset_definition d ON d.id=i.asset_definition_id
         JOIN app.asset_owner o ON o.id=i.owner_id WHERE d.sealed_product_id=$1 AND o.account_id=$2",
        &[&id,&buyer],
    ).await?.get(0);

    set_auth_claims(&c, subject).await?;
    let cached: Value = c
        .query_one("SELECT app.read_my_supply_shop($1)", &[&code])
        .await?
        .get(0);
    let legacy: Value = c
        .query_one("SELECT app.read_set_supply_shop($1)", &[&code])
        .await?
        .get(0);
    assert_eq!(cached, legacy);
    assert_eq!(cached["data"]["pools"][0]["products"][0]["id"], json!(id));
    let version = "SELECT app.read_my_shop_version()->'data'->>'version'";
    let initial: String = c.query_one(version, &[]).await?.get(0);
    let remote = connection().await?;
    remote
        .execute(
            "UPDATE app.set_supply_pool SET reserved_pack_units=7 WHERE id=$1",
            &[&pool],
        )
        .await?;
    let held: String = c.query_one(version, &[]).await?.get(0);
    assert_ne!(initial, held);
    let changed: Value = c
        .query_one("SELECT app.read_my_supply_shop($1)", &[&code])
        .await?
        .get(0);
    assert_eq!(changed["data"]["pools"][0]["reservedPackUnits"], 7);
    assert_eq!(
        changed["data"]["pools"][0]["products"][0]["availableQuantity"],
        92
    );
    remote
        .execute(
            "DELETE FROM app.supply_product_projection WHERE pool_id=$1",
            &[&pool],
        )
        .await?;
    let rebuilt: Value = c
        .query_one("SELECT app.read_my_supply_shop($1)", &[&code])
        .await?
        .get(0);
    assert_eq!(rebuilt, changed);
    remote
        .execute(
            "UPDATE app.set_supply_pool SET reserved_pack_units=0 WHERE id=$1",
            &[&pool],
        )
        .await?;
    let released: String = c.query_one(version, &[]).await?.get(0);
    assert_ne!(released, held);
    assert_ne!(released, initial);
    c.batch_execute("RESET ROLE").await?;

    // A rare variant loses a sheet after purchase. Even an unrelated qualified
    // recipe must not let a stale cart or an opening through.
    super::pricing::product(&c, true).await?;
    c.execute(
        r#"UPDATE app.sealed_product SET booster_config_json =
        jsonb_insert(booster_config_json,'{variants,1}',
        '{"weight":1,"slots":[{"sheetKey":"missing","count":1}]}') WHERE id=$1"#,
        &[&id],
    )
    .await?;
    set_auth_claims(&c, subject).await?;
    let republished: String = c.query_one(version, &[]).await?.get(0);
    assert_ne!(republished, released);
    let shop: Value = c
        .query_one("SELECT app.read_set_supply_shop($1)", &[&code])
        .await?
        .get(0);
    assert_eq!(shop["data"]["pools"][0]["products"], json!([]));
    let quote: Value = c
        .query_one(
            "SELECT app.read_sealed_product_quote($1,$2,1)",
            &[&pool, &id],
        )
        .await?
        .get(0);
    assert_eq!(quote["status"], "fail");
    c.batch_execute("RESET ROLE").await?;
    let replay: Value = c
        .query_one(buy, &[&buyer, &pool, &id, &purchase])
        .await?
        .get(0);
    assert_eq!(paid, replay);
    let stale: Value = c
        .query_one(buy, &[&buyer, &pool, &id, &Uuid::new_v4()])
        .await?
        .get(0);
    assert!(stale["data"]["product"].is_string(), "{stale}");
    let open = "SELECT app.open_pack($1,$2,$3)";
    let blocked: Value = c
        .query_one(open, &[&buyer, &inv, &Uuid::new_v4()])
        .await?
        .get(0);
    assert_eq!(blocked["data"]["pack"], "opening recipe not qualified");
    let remaining: i64 = c
        .query_one(
            "SELECT remaining_pack_units FROM app.set_supply_pool WHERE id=$1",
            &[&pool],
        )
        .await?
        .get(0);
    assert_eq!(remaining, 99);

    sync_booster(&c, id).await?;
    let request = Uuid::new_v4();
    let opened: Value = c.query_one(open, &[&buyer, &inv, &request]).await?.get(0);
    let replay: Value = c.query_one(open, &[&buyer, &inv, &request]).await?.get(0);
    assert_eq!(opened, replay);
    let receipt = Uuid::parse_str(opened["data"]["resourceId"].as_str().unwrap())?;
    let result: Value = c
        .query_one("SELECT app.read_pack_open($1,$2)", &[&buyer, &receipt])
        .await?
        .get(0);
    let outcome: PackOutcome = serde_json::from_value(result)?;
    outcome.validate()?;
    assert_eq!(outcome.recipe_id, id);
    assert_eq!(outcome.contents[0].quantity.to_string(), "14");
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn unified_supply_reservations_shift_smooth_v2_price_block_oversell_and_enforce_caps()
-> TestResult {
    let c = connection().await?;
    let (host, host_sub) = account(&c).await?;
    let (buyer, buyer_sub) = account(&c).await?;
    let reserve_cost: i64 = c
        .query_one(
            "SELECT app.quote_set_pool_sku_coins(1000,1,70,100,100)::bigint",
            &[],
        )
        .await?
        .get(0);
    credit_coins(&c, host, reserve_cost + 1).await?;
    credit_coins(&c, buyer, 250_000).await?;
    let (set_code, sp_id) = play_booster(&c).await?;
    sync_booster(&c, sp_id).await?;
    let release_ref = format!("rel:{}", Uuid::new_v4().simple());
    let pub_res: Value = c
        .query_one(
            "SELECT app.publish_set_supply_pool($1, 100, 100, 10000, 100, 'quarterly', $2)",
            &[&set_code, &release_ref],
        )
        .await?
        .get(0);
    assert_eq!(pub_res["status"], "success", "{pub_res}");
    let pool_id = Uuid::parse_str(pub_res["data"]["poolId"].as_str().unwrap())?;

    // Unprivileged roles cannot invoke internal reservation functions.
    for role in ["anon", "authenticated"] {
        c.batch_execute(&format!("SET ROLE {role}")).await?;
        assert_eq!(
            c.query_one("SELECT app.sweep_expired_supply_reservations()", &[])
                .await
                .unwrap_err()
                .code(),
            Some(&SqlState::INSUFFICIENT_PRIVILEGE)
        );
        c.batch_execute("RESET ROLE").await?;
    }

    // Reserve 70 packs for an event prize pool -> requires sufficient active event_entry coin hold.
    let event_ref = Uuid::new_v4();
    let tiny_hold = create_coin_hold(&c, host, 1, &format!("{event_ref}:tiny")).await?;
    let res_underfunded: Value = c
        .query_one(
            "SELECT app.reserve_set_supply_units($1,$2,$3,$4,'prize_pack',10,$5,clock_timestamp() + interval '30 minutes')",
            &[&pool_id, &sp_id, &event_ref, &host, &tiny_hold],
        )
        .await?
        .get(0);
    assert_eq!(res_underfunded["status"], "fail", "{res_underfunded}");

    let hold_id = create_coin_hold(&c, host, reserve_cost, &event_ref.to_string()).await?;
    let res_past: Value = c
        .query_one(
            "SELECT app.reserve_set_supply_units($1,$2,$3,$4,'prize_pack',10,$5,clock_timestamp() - interval '1 minute')",
            &[&pool_id, &sp_id, &event_ref, &host, &hold_id],
        )
        .await?
        .get(0);
    assert_eq!(res_past["status"], "fail", "{res_past}");

    let res_70: Value = c
        .query_one(
            "SELECT app.reserve_set_supply_units($1,$2,$3,$4,'prize_pack',70,$5,clock_timestamp() + interval '30 minutes')",
            &[&pool_id, &sp_id, &event_ref, &host, &hold_id],
        )
        .await?
        .get(0);
    assert_eq!(res_70["status"], "success", "{res_70}");

    // Exceeding the 72-pack prize cap for the same event is rejected cleanly.
    let res_over: Value = c
        .query_one(
            "SELECT app.reserve_set_supply_units($1,$2,$3,$4,'prize_pack',3,$5,clock_timestamp() + interval '30 minutes')",
            &[&pool_id, &sp_id, &event_ref, &host, &hold_id],
        )
        .await?
        .get(0);
    assert_eq!(res_over["status"], "fail", "{res_over}");
    assert!(res_over["data"]["limit"].is_string(), "{res_over}");

    // Read shop as buyer: only 30 packs remain available and Smooth V2 unit price has already shifted up (> 1000).
    set_auth_claims(&c, buyer_sub).await?;
    let shop: Value = c
        .query_one("SELECT app.read_set_supply_shop($1)", &[&set_code])
        .await?
        .get(0);
    c.batch_execute("RESET ROLE").await?;
    let pool_view = &shop["data"]["pools"][0];
    assert_eq!(pool_view["reservedPackUnits"].as_i64(), Some(70));
    let prod_view = &pool_view["products"][0];
    assert_eq!(prod_view["availableQuantity"].as_i64(), Some(30));
    let shifted_unit_price: i64 = prod_view["unitQuoteCoins"].as_str().unwrap().parse()?;
    assert!(
        shifted_unit_price > 1_000,
        "expected Smooth V2 shift, got {shifted_unit_price}"
    );

    // Buyer cannot oversell into reserved stock (31 fails; 10 succeeds).
    let req_fail = Uuid::new_v4();
    let buy_fail: Value = c
        .query_one(
            "SELECT app.buy_sealed_product($1,$2,$3,31,'200000',$4)",
            &[&buyer, &pool_id, &sp_id, &req_fail],
        )
        .await?
        .get(0);
    assert_eq!(buy_fail["status"], "fail", "{buy_fail}");

    let req_ok = Uuid::new_v4();
    let buy_ok: Value = c
        .query_one(
            "SELECT app.buy_sealed_product($1,$2,$3,10,'200000',$4)",
            &[&buyer, &pool_id, &sp_id, &req_ok],
        )
        .await?
        .get(0);
    assert_eq!(buy_ok["status"], "success", "{buy_ok}");
    assert_eq!(buy_ok["data"]["remainingPackUnits"].as_str(), Some("90"));

    // RLS: host can read own reservation; buyer cannot read host's reservation.
    set_auth_claims(&c, host_sub).await?;
    let host_seen: i64 = c
        .query_one(
            "SELECT count(*) FROM app.event_supply_reservation WHERE event_ref=$1",
            &[&event_ref],
        )
        .await?
        .get(0);
    assert_eq!(host_seen, 1);
    c.batch_execute("RESET ROLE").await?;

    set_auth_claims(&c, buyer_sub).await?;
    let buyer_seen: i64 = c
        .query_one(
            "SELECT count(*) FROM app.event_supply_reservation WHERE event_ref=$1",
            &[&event_ref],
        )
        .await?
        .get(0);
    assert_eq!(buyer_seen, 0);
    c.batch_execute("RESET ROLE").await?;

    // Consume reservation -> remaining drops from 90 to 20, reserved drops from 70 to 0.
    let consumed: i32 = c
        .query_one(
            "SELECT app.consume_event_supply_reservations($1)",
            &[&event_ref],
        )
        .await?
        .get(0);
    assert_eq!(consumed, 1);
    let row = c
        .query_one(
            "SELECT remaining_pack_units, reserved_pack_units FROM app.set_supply_pool WHERE id=$1",
            &[&pool_id],
        )
        .await?;
    let (rem, res): (i64, i64) = (row.get(0), row.get(1));
    assert_eq!(rem, 20);
    assert_eq!(res, 0);

    // Slippage guard rejects purchase when max_total_coins is below Smooth V2 quote.
    let req_slip = Uuid::new_v4();
    let buy_slip: Value = c
        .query_one(
            "SELECT app.buy_sealed_product($1,$2,$3,5,'100',$4)",
            &[&buyer, &pool_id, &sp_id, &req_slip],
        )
        .await?
        .get(0);
    assert_eq!(buy_slip["status"], "fail", "{buy_slip}");
    assert!(buy_slip["data"]["price"].is_string(), "{buy_slip}");

    // Buying remaining 20 packs exhausts the pool cleanly.
    let req_exhaust = Uuid::new_v4();
    let buy_exhaust: Value = c
        .query_one(
            "SELECT app.buy_sealed_product($1,$2,$3,20,'200000',$4)",
            &[&buyer, &pool_id, &sp_id, &req_exhaust],
        )
        .await?
        .get(0);
    assert_eq!(buy_exhaust["status"], "success", "{buy_exhaust}");
    let pool_state: String = c
        .query_one(
            "SELECT state FROM app.set_supply_pool WHERE id=$1",
            &[&pool_id],
        )
        .await?
        .get(0);
    assert_eq!(pool_state, "exhausted");
    Ok(())
}
