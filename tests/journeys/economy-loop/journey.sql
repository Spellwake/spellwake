-- Full-System Black-Box Journey 3: Economy Loop (Stripe + Packs + Marketplace + P2P Trade + Predictions)
-- Exercises real production RPCs across real Postgres roles (anon, authenticated, service_role, owner):
--   1. Complete GRANT security matrix (incl. quote_packs, service_role denials on internal writers, DML isolation)
--      + 2 real Day-0 accounts registered via register_account_command
--   2. Full Stripe purchase lifecycle: reserve (+replay) -> claim -> ack -> capture webhook (+replay & conflict guard)
--      -> commit paid (once-only grant + read_my_purchase + read_my_purchases + Buyer IDOR denial)
--      -> reversed (revoked, 0 active) -> restored (immutable 2-row grant history)
--   3. Booster pack supply: qualify_booster_recipe + qualify_booster_opening + publish_supply_window -> quote_packs (exact 2100)
--      + authenticated read_my_pack_quote -> pack_buy (+replay) -> pack_open (+replay, strict 1-card mint, seed hidden, Buyer IDOR denial)
--   4. Marketplace listings: Day-0 fair-market band rejection -> lowest-ask enforcement on packs + listing_cancel hold release
--      -> card listing + authenticated read_my_market / read_my_market_listing (anonymized) -> self-buy/underpay/replay guards (exact reasons)
--      -> listing_buy -> exact 3% burn fee & card/coin conservation
--   5. Direct P2P Player Trade: anti-RMT unbalanced gift blocked & cancel hold release -> balanced card-for-coins trade
--      (+replay, conflict & outsider guards, authenticated read_my_trade) -> exact conservation & hold consumed
--   6. Prediction markets: live open matching with price improvement (YES @ 60 x 3 + NO @ 50 x 2) + partial-fill cancel_order
--      + authenticated read_my_prediction_* facades + closed YES-wins (+80/-80), NO-wins (-120/+120), and VOID (0/0) settlements
--      + double-entry ledger_posting zero-sum & non-negative asset_availability checks

\set ON_ERROR_STOP on

DO $journey3$
DECLARE
  v_fn record;
  v_back uuid;
  v_sleeve uuid;
  v_dice uuid;

  v_seller_sub uuid := gen_random_uuid();
  v_seller_sess uuid := gen_random_uuid();
  v_seller uuid;
  v_seller_owner uuid;
  v_claims_seller text;

  v_buyer_sub uuid := gen_random_uuid();
  v_buyer_sess uuid := gen_random_uuid();
  v_buyer uuid;
  v_buyer_owner uuid;
  v_claims_buyer text;

  v_coin_def uuid;
  v_res jsonb;
  v_res2 jsonb;
  v_cnt bigint;

  -- Step 2: Stripe
  v_previous_provider text;
  v_cosmetic_paid uuid := gen_random_uuid();
  v_stripe_req uuid := gen_random_uuid();
  v_terms jsonb;
  v_purchase_id uuid;
  v_ticket jsonb;
  v_ev_paid uuid;
  v_ev_rev uuid;
  v_ev_rest uuid;
  v_conflict_blocked boolean := false;
  v_err_state text;
  v_err_msg text;

  -- Step 3: Packs
  v_set_id uuid := gen_random_uuid();
  v_prod_id uuid := gen_random_uuid();
  v_recipe_id uuid := gen_random_uuid();
  v_slot_id uuid := gen_random_uuid();
  v_def1 uuid := gen_random_uuid();
  v_def2 uuid := gen_random_uuid();
  v_print1 uuid := gen_random_uuid();
  v_print2 uuid := gen_random_uuid();
  v_card_asset1 uuid := gen_random_uuid();
  v_card_asset2 uuid := gen_random_uuid();
  v_pack_asset_def uuid;
  v_pack_inv_id uuid;
  v_plan jsonb := '{"version":"pack-opening-v1","groups":[]}'::jsonb;
  v_plan_hash text;
  v_quote jsonb;
  v_quote_extra jsonb;
  v_pack_buy_req uuid := gen_random_uuid();
  v_pack_open_req uuid := gen_random_uuid();
  v_seller_bal_before numeric;
  v_seller_bal_after numeric;
  v_pack_open_id uuid;
  v_opened_asset_def uuid;

  -- Step 4: Marketplace
  v_assessed jsonb;
  v_pack_assessed jsonb;
  v_fair_price numeric;
  v_pack_fair numeric;
  v_expected_fee numeric;
  v_list_exp uuid;
  v_list_cheap uuid;
  v_list_card uuid;
  v_buyer_bal_before numeric;
  v_buyer_bal_after numeric;
  v_seller_card_qty numeric;
  v_buyer_card_qty numeric;
  v_avail_before numeric;
  v_avail_after numeric;

  -- Step 5: Direct P2P Trade
  v_gift_trade_id uuid;
  v_trade_id uuid;
  v_trade_req uuid := gen_random_uuid();

  -- Step 6: Predictions
  v_future_date date := ((clock_timestamp() AT TIME ZONE 'UTC')::date + 2);
  v_slot_yes date := date '1000-01-01' - ((abs(hashtext(gen_random_uuid()::text)) % 100000) + 10);
  v_slot_no date := date '1000-01-01' - ((abs(hashtext(gen_random_uuid()::text)) % 100000) + 120000);
  v_slot_void date := date '1000-01-01' - ((abs(hashtext(gen_random_uuid()::text)) % 100000) + 240000);
  v_slot_text text;
  v_slot_data jsonb;
  v_slot_receipt_id uuid;
  v_obs_id uuid;
  v_market_open uuid := gen_random_uuid();
  v_ord_open_yes uuid;
  v_ord_open_no uuid;
  v_market_id uuid;
  v_ord_yes uuid;
  v_ord_no uuid;
  v_hold_yes uuid;
  v_hold_no uuid;
  v_op_yes uuid;
  v_op_no uuid;
  v_op_match uuid;
  v_pair_id uuid;
  v_s_coin_inv uuid;
  v_b_coin_inv uuid;
  v_yes_before numeric;
  v_no_before numeric;
  v_yes_after numeric;
  v_no_after numeric;
  v_case_idx integer;
  v_case_dates date[];
  v_case_prices text[];
  v_case_outcomes text[];
  v_case_yes_deltas numeric[];
  v_case_no_deltas numeric[];
  v_case_hold_states text[];
  v_net_posting numeric;
BEGIN
  -- -------------------------------------------------------------------------
  -- 1. Complete GRANT Security Matrix + DML Isolation + 2 Day-0 Accounts
  -- -------------------------------------------------------------------------
  FOR v_fn IN
    SELECT * FROM (VALUES
      -- Backend service_role facades
      ('app.reserve_stripe_purchase(uuid,uuid,uuid,uuid,jsonb)', false, false, true),
      ('app.claim_stripe_creation(uuid)', false, false, true),
      ('app.ack_stripe_checkout(uuid,text,text,text,timestamp with time zone,text)', false, false, true),
      ('app.read_stripe_purchase(uuid)', false, false, true),
      ('app.capture_stripe_event(text,text,jsonb,timestamp with time zone)', false, false, true),
      ('app.commit_stripe_effect(uuid,uuid,numeric,jsonb,text,text)', false, false, true),
      ('app.quote_packs(uuid,integer)', false, false, true),
      ('app.execute_economy_command(uuid,uuid,jsonb)', false, false, true),
      ('app.execute_prediction_command(uuid,uuid,jsonb)', false, false, true),
      ('app.record_prediction_observation(uuid,uuid,jsonb)', false, false, true),
      ('app.resolve_prediction(uuid)', false, false, true),
      -- Owner-only internal economy/prediction writers (service_role MUST be denied!)
      ('app.buy_packs(uuid,uuid,integer,uuid,text,text,uuid)', false, false, false),
      ('app.open_pack(uuid,uuid,uuid)', false, false, false),
      ('app.buy_listing(uuid,uuid,text,text,uuid)', false, false, false),
      ('app.cancel_listing(uuid,uuid,uuid)', false, false, false),
      ('app.create_trade(uuid,uuid,jsonb,jsonb,uuid)', false, false, false),
      ('app.respond_trade(uuid,uuid,text,uuid)', false, false, false),
      ('app.place_prediction_order(uuid,uuid,text,text,text,uuid)', false, false, false),
      ('app.cancel_prediction_order(uuid,uuid,uuid)', false, false, false),
      -- Authenticated player read facades
      ('app.read_my_purchase(uuid)', false, true, false),
      ('app.read_my_purchases(uuid,integer)', false, true, false),
      ('app.read_my_pack_quote(uuid,integer)', false, true, false),
      ('app.read_my_pack_open(uuid)', false, true, false),
      ('app.read_my_market(uuid,integer,boolean)', false, true, false),
      ('app.read_my_market_listing(uuid)', false, true, false),
      ('app.read_my_trade(uuid)', false, true, false),
      ('app.read_my_prediction_market(uuid)', false, true, false),
      ('app.read_my_prediction_orders(uuid,uuid,integer)', false, true, false),
      ('app.read_my_prediction_positions(uuid,uuid,integer)', false, true, false)
    ) AS t(sig, exp_anon, exp_auth, exp_svc)
  LOOP
    IF has_function_privilege('anon', v_fn.sig, 'EXECUTE') IS DISTINCT FROM v_fn.exp_anon THEN
      RAISE EXCEPTION 'SECURITY: GRANT mismatch for anon on %', v_fn.sig;
    END IF;
    IF has_function_privilege('authenticated', v_fn.sig, 'EXECUTE') IS DISTINCT FROM v_fn.exp_auth THEN
      RAISE EXCEPTION 'SECURITY: GRANT mismatch for authenticated on %', v_fn.sig;
    END IF;
    IF has_function_privilege('service_role', v_fn.sig, 'EXECUTE') IS DISTINCT FROM v_fn.exp_svc THEN
      RAISE EXCEPTION 'SECURITY: GRANT mismatch for service_role on %', v_fn.sig;
    END IF;
  END LOOP;

  -- Verify anon / authenticated / service_role have ZERO direct DML on canonical financial tables
  IF has_table_privilege('anon', 'app.inventory_asset', 'INSERT')
     OR has_table_privilege('authenticated', 'app.inventory_asset', 'UPDATE')
     OR has_table_privilege('service_role', 'app.inventory_asset', 'UPDATE')
     OR has_table_privilege('authenticated', 'app.ledger_operation', 'INSERT')
     OR has_table_privilege('service_role', 'app.ledger_operation', 'INSERT')
     OR has_table_privilege('authenticated', 'app.purchase', 'UPDATE')
     OR has_table_privilege('service_role', 'app.purchase', 'UPDATE')
     OR has_table_privilege('authenticated', 'app.cosmetic_grant', 'INSERT')
     OR has_table_privilege('service_role', 'app.cosmetic_grant', 'INSERT') THEN
    RAISE EXCEPTION 'SECURITY: direct DML privilege leaked on canonical ledger/purchase/grant tables!';
  END IF;

  SELECT id INTO STRICT v_back FROM app.cosmetic WHERE kind = 'back' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_sleeve FROM app.cosmetic WHERE kind = 'sleeve' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_dice FROM app.cosmetic WHERE kind = 'dice' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;

  INSERT INTO auth.users (id, email) VALUES
    (v_seller_sub, 'j3-seller-' || left(md5(v_seller_sub::text), 8) || '@example.com'),
    (v_buyer_sub, 'j3-buyer-' || left(md5(v_buyer_sub::text), 8) || '@example.com');
  PERFORM test_fixture.seed_auth_authority(v_seller_sub, v_seller_sess);
  PERFORM test_fixture.seed_auth_authority(v_buyer_sub, v_buyer_sess);
  v_claims_seller := test_fixture.claims_for_subject(v_seller_sub)::text;
  v_claims_buyer := test_fixture.claims_for_subject(v_buyer_sub)::text;

  SET LOCAL ROLE service_role;
  v_res := app.register_account_command(v_seller_sub, v_seller_sess, 'J3Seller' || left(md5(v_seller_sub::text), 6), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'register seller failed: %', v_res; END IF;
  v_seller := (v_res#>>'{data,accountId}')::uuid;

  v_res := app.register_account_command(v_buyer_sub, v_buyer_sess, 'J3Buyer' || left(md5(v_buyer_sub::text), 6), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'register buyer failed: %', v_res; END IF;
  v_buyer := (v_res#>>'{data,accountId}')::uuid;
  RESET ROLE;

  SELECT id INTO STRICT v_seller_owner FROM app.asset_owner WHERE account_id = v_seller AND state = 'active';
  SELECT id INTO STRICT v_buyer_owner FROM app.asset_owner WHERE account_id = v_buyer AND state = 'active';
  SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';

  -- Credit Seller & Buyer +10,500 coins each (4,500 Day-0 signup + 10,500 = 15,000 each) through real double-entry ledger_operation
  DECLARE
    v_topup_op uuid;
    v_s_coin uuid := app.ensure_inventory(v_seller_owner, v_coin_def);
    v_b_coin uuid := app.ensure_inventory(v_buyer_owner, v_coin_def);
  BEGIN
    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('quest_reward', 'j3-topup-' || v_seller::text, 'j3_setup', v_seller, clock_timestamp(), 'pending')
    RETURNING id INTO v_topup_op;
    INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref) VALUES
      (v_topup_op, v_s_coin, 'credit', 10500, 'quest_reward', 'j3-topup-s'),
      (v_topup_op, v_b_coin, 'credit', 10500, 'quest_reward', 'j3-topup-b');
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_topup_op;
  END;

  RAISE NOTICE 'JOURNEY_PASS: Step 1 29-RPC GRANT matrix (incl. service_role writer isolation & DML denies) and 2 Day-0 accounts registered with 15,000 coins each';

  -- -------------------------------------------------------------------------
  -- 2. Full Stripe Checkout -> Webhook Capture (+Replay & Conflict) -> Paid -> Reversed -> Restored
  -- -------------------------------------------------------------------------
  INSERT INTO app.cosmetic (id, kind, asset_ref, state)
  VALUES (v_cosmetic_paid, 'back', 'j3:stripe-cosmetic', 'active');

  v_terms := jsonb_build_object(
    'version', 1,
    'priceId', 'price_j3_cosmetic',
    'currency', 'usd',
    'minorUnits', '500',
    'apiVersion', '2026-10-28.endive',
    'live', false,
    'successUrl', 'https://app.example/return',
    'cancelUrl', 'https://app.example/cancel'
  );

  -- Only new purchases require Stripe. Replay and settlement must survive a provider switch.
  SELECT provider INTO STRICT v_previous_provider FROM app.cosmetic_checkout WHERE singleton FOR UPDATE;
  UPDATE app.cosmetic_checkout SET provider = 'stripe' WHERE singleton;
  SET LOCAL ROLE service_role;
  v_res := app.reserve_stripe_purchase(v_seller_sub, v_seller_sess, v_stripe_req, v_cosmetic_paid, v_terms);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'reserve_stripe_purchase failed: %', v_res; END IF;
  v_purchase_id := (v_res#>>'{data,resourceId}')::uuid;

  RESET ROLE;
  UPDATE app.cosmetic_checkout SET provider = v_previous_provider WHERE singleton;
  SET LOCAL ROLE service_role;
  v_res2 := app.reserve_stripe_purchase(v_seller_sub, v_seller_sess, v_stripe_req, v_cosmetic_paid, NULL);
  IF v_res2 IS DISTINCT FROM v_res THEN RAISE EXCEPTION 'reserve_stripe_purchase replay mismatch: %', v_res2; END IF;

  v_res := app.claim_stripe_creation(v_purchase_id);
  IF v_res->>'deadline' IS NULL THEN RAISE EXCEPTION 'claim_stripe_creation missing deadline: %', v_res; END IF;

  v_ticket := app.read_stripe_purchase(v_purchase_id);
  v_res := app.ack_stripe_checkout(
    v_purchase_id, 'cs_test_j3', 'pi_j3', 'https://checkout.stripe.com/c/pay/j3',
    clock_timestamp() + interval '1 hour', v_ticket->>'termsHash'
  );
  IF v_res->>'state' IS DISTINCT FROM 'pending' THEN
    RAISE EXCEPTION 'ack_stripe_checkout did not transition to pending: %', v_res;
  END IF;

  v_res := app.capture_stripe_event(
    'evt_j3_webhook', 'checkout.session.completed',
    jsonb_build_object(
      'version', 1, 'kind', 'webhook',
      'bodyHash', encode(sha256('j3-paid-body'::bytea), 'hex'),
      'apiVersion', '2026-10-28.endive', 'live', false,
      'targetId', 'cs_test_j3', 'purchaseRevision', (app.read_stripe_purchase(v_purchase_id)->>'revision')
    ),
    clock_timestamp()
  );
  v_ev_paid := (v_res->>'id')::uuid;
  v_res2 := app.capture_stripe_event(
    'evt_j3_webhook', 'checkout.session.completed',
    jsonb_build_object(
      'version', 1, 'kind', 'webhook',
      'bodyHash', encode(sha256('j3-paid-body'::bytea), 'hex'),
      'apiVersion', '2026-10-28.endive', 'live', false,
      'targetId', 'cs_test_j3', 'purchaseRevision', (app.read_stripe_purchase(v_purchase_id)->>'revision')
    ),
    clock_timestamp() + interval '1 minute'
  );
  IF (v_res2->>'id')::uuid IS DISTINCT FROM v_ev_paid THEN
    RAISE EXCEPTION 'capture_stripe_event replay returned different ID!';
  END IF;

  v_conflict_blocked := false;
  BEGIN
    PERFORM app.capture_stripe_event(
      'evt_j3_webhook', 'checkout.session.completed',
      jsonb_build_object(
        'version', 1, 'kind', 'webhook',
        'bodyHash', encode(sha256('j3-TAMPERED-body'::bytea), 'hex'),
        'apiVersion', '2026-10-28.endive', 'live', false,
        'targetId', 'cs_test_j3', 'purchaseRevision', (app.read_stripe_purchase(v_purchase_id)->>'revision')
      ),
      clock_timestamp()
    );
  EXCEPTION WHEN check_violation OR unique_violation OR raise_exception THEN
    GET STACKED DIAGNOSTICS v_err_state = RETURNED_SQLSTATE, v_err_msg = MESSAGE_TEXT;
    IF v_err_msg ILIKE '%conflict%' OR v_err_msg ILIKE '%differ%' OR v_err_msg ILIKE '%hash%' OR v_err_state = '23514' THEN
      v_conflict_blocked := true;
    ELSE
      RAISE EXCEPTION 'Unexpected error on tampered capture_stripe_event: % (%)', v_err_msg, v_err_state;
    END IF;
  END;
  IF NOT v_conflict_blocked THEN
    RAISE EXCEPTION 'SECURITY: capture_stripe_event allowed tampered payload for existing Stripe event ID!';
  END IF;

  -- Commit PAID effect via api:reconciliation source -> once-only grant!
  v_ticket := app.read_stripe_purchase(v_purchase_id);
  v_ev_paid := (app.capture_stripe_event(
    'api-read:' || encode(sha256('j3-paid-recon'::bytea), 'hex'), 'api:reconciliation',
    jsonb_build_object(
      'version', 1, 'kind', 'api_read',
      'bodyHash', encode(sha256('j3-paid-recon'::bytea), 'hex'),
      'apiVersion', '2026-10-28.endive', 'live', false,
      'targetId', 'cs_test_j3', 'purchaseRevision', v_ticket->>'revision'
    ),
    NULL
  )->>'id')::uuid;
  v_res := app.commit_stripe_effect(
    v_purchase_id, v_ev_paid, (v_ticket->>'revision')::numeric,
    jsonb_build_object(
      'version', 1, 'kind', 'paid',
      'effectKey', encode(sha256(('paid:' || encode(sha256('pi_j3'::bytea), 'hex'))::bytea), 'hex'),
      'termsHash', v_ticket->>'termsHash',
      'sourceObjectKey', encode(sha256('cs_test_j3'::bytea), 'hex'),
      'checkoutKey', encode(sha256('cs_test_j3'::bytea), 'hex'),
      'paymentKey', encode(sha256('pi_j3'::bytea), 'hex'),
      'chargeKey', encode(sha256('ch_j3'::bytea), 'hex'),
      'paid', true, 'amountMinor', '500', 'currency', 'usd'
    ),
    'cs_test_j3', 'pi_j3'
  );
  IF v_res->>'state' IS DISTINCT FROM 'paid' OR v_res->>'disposition' IS DISTINCT FROM 'applied' THEN
    RAISE EXCEPTION 'commit_stripe_effect (paid) failed: %', v_res;
  END IF;

  v_ticket := app.read_stripe_purchase(v_purchase_id);
  v_res2 := app.commit_stripe_effect(
    v_purchase_id,
    (app.capture_stripe_event(
      'api-read:' || encode(sha256('j3-paid-recon-2'::bytea), 'hex'), 'api:reconciliation',
      jsonb_build_object(
        'version', 1, 'kind', 'api_read',
        'bodyHash', encode(sha256('j3-paid-recon-2'::bytea), 'hex'),
        'apiVersion', '2026-10-28.endive', 'live', false,
        'targetId', 'cs_test_j3', 'purchaseRevision', v_ticket->>'revision'
      ),
      NULL
    )->>'id')::uuid,
    (v_ticket->>'revision')::numeric,
    jsonb_build_object(
      'version', 1, 'kind', 'paid',
      'effectKey', encode(sha256(('paid:' || encode(sha256('pi_j3'::bytea), 'hex'))::bytea), 'hex'),
      'termsHash', v_ticket->>'termsHash',
      'sourceObjectKey', encode(sha256('cs_test_j3'::bytea), 'hex'),
      'checkoutKey', encode(sha256('cs_test_j3'::bytea), 'hex'),
      'paymentKey', encode(sha256('pi_j3'::bytea), 'hex'),
      'chargeKey', encode(sha256('ch_j3'::bytea), 'hex'),
      'paid', true, 'amountMinor', '500', 'currency', 'usd'
    ),
    'cs_test_j3', 'pi_j3'
  );
  IF v_res2->>'disposition' IS DISTINCT FROM 'noop' THEN
    RAISE EXCEPTION 'Second paid Stripe notification was not a noop: %', v_res2;
  END IF;
  RESET ROLE;

  SELECT count(*) INTO v_cnt FROM app.cosmetic_grant WHERE account_id = v_seller AND cosmetic_id = v_cosmetic_paid AND state = 'active';
  IF v_cnt IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Expected exactly 1 active Stripe cosmetic_grant, got %', v_cnt;
  END IF;

  -- Authenticated read_my_purchase & read_my_purchases (no Stripe internal IDs leaked) + cross-account IDOR denial for Buyer!
  PERFORM set_config('request.jwt.claims', v_claims_seller, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_purchase(v_purchase_id);
  v_res2 := app.read_my_purchases(NULL, 10);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res#>>'{data,state}' IS DISTINCT FROM 'paid'
     OR v_res2->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(v_res2#>'{data,items}') IS DISTINCT FROM 1
     OR v_res2::text LIKE '%price_j3_cosmetic%' OR v_res2::text LIKE '%pi_j3%' THEN
    RAISE EXCEPTION 'Authenticated read_my_purchase(s) mismatch or internal Stripe ID leak: r1=%, r2=%', v_res, v_res2;
  END IF;

  PERFORM set_config('request.jwt.claims', v_claims_buyer, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_purchase(v_purchase_id);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY IDOR: Buyer could read Seller Stripe purchase: %', v_res;
  END IF;

  -- Commit REVERSED effect -> 0 active, 1 revoked!
  SET LOCAL ROLE service_role;
  v_ticket := app.read_stripe_purchase(v_purchase_id);
  v_ev_rev := (app.capture_stripe_event(
    'api-read:' || encode(sha256('j3-rev-body'::bytea), 'hex'), 'api:reconciliation',
    jsonb_build_object(
      'version', 1, 'kind', 'api_read',
      'bodyHash', encode(sha256('j3-rev-body'::bytea), 'hex'),
      'apiVersion', '2026-10-28.endive', 'live', false,
      'targetId', 'du_j3', 'purchaseRevision', v_ticket->>'revision'
    ),
    NULL
  )->>'id')::uuid;
  v_res := app.commit_stripe_effect(
    v_purchase_id, v_ev_rev, (v_ticket->>'revision')::numeric,
    jsonb_build_object(
      'version', 1, 'kind', 'reversed',
      'effectKey', encode(sha256(('reversed:' || encode(sha256('pi_j3'::bytea), 'hex') || ':' || encode(sha256('txn_rev_j3'::bytea), 'hex'))::bytea), 'hex'),
      'termsHash', v_ticket->>'termsHash',
      'sourceObjectKey', encode(sha256('du_j3'::bytea), 'hex'),
      'checkoutKey', encode(sha256('cs_test_j3'::bytea), 'hex'),
      'paymentKey', encode(sha256('pi_j3'::bytea), 'hex'),
      'chargeKey', encode(sha256('ch_j3'::bytea), 'hex'),
      'disputeKey', encode(sha256('du_j3'::bytea), 'hex'),
      'movementKey', encode(sha256('txn_rev_j3'::bytea), 'hex'),
      'reversalKey', encode(sha256('txn_rev_j3'::bytea), 'hex'),
      'paid', true, 'amountMinor', '500', 'currency', 'usd'
    ),
    'cs_test_j3', 'pi_j3'
  );
  RESET ROLE;
  IF v_res->>'state' IS DISTINCT FROM 'reversed' OR v_res->>'disposition' IS DISTINCT FROM 'applied' THEN
    RAISE EXCEPTION 'Stripe reversal did not apply cleanly: %', v_res;
  END IF;
  IF EXISTS (SELECT 1 FROM app.cosmetic_grant WHERE account_id = v_seller AND cosmetic_id = v_cosmetic_paid AND state = 'active')
     OR (SELECT count(*) FROM app.cosmetic_grant WHERE account_id = v_seller AND cosmetic_id = v_cosmetic_paid AND state = 'revoked') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Stripe reversal grant state invalid!';
  END IF;

  -- Commit RESTORED effect (dispute won) -> immutable 2-row history (1 revoked + 1 active)!
  SET LOCAL ROLE service_role;
  v_ticket := app.read_stripe_purchase(v_purchase_id);
  v_ev_rest := (app.capture_stripe_event(
    'api-read:' || encode(sha256('j3-rest-body'::bytea), 'hex'), 'api:reconciliation',
    jsonb_build_object(
      'version', 1, 'kind', 'api_read',
      'bodyHash', encode(sha256('j3-rest-body'::bytea), 'hex'),
      'apiVersion', '2026-10-28.endive', 'live', false,
      'targetId', 'du_j3', 'purchaseRevision', v_ticket->>'revision'
    ),
    NULL
  )->>'id')::uuid;
  v_res := app.commit_stripe_effect(
    v_purchase_id, v_ev_rest, (v_ticket->>'revision')::numeric,
    jsonb_build_object(
      'version', 1, 'kind', 'restored',
      'effectKey', encode(sha256(('restored:' || encode(sha256('pi_j3'::bytea), 'hex') || ':' || encode(sha256('txn_rest_j3'::bytea), 'hex'))::bytea), 'hex'),
      'termsHash', v_ticket->>'termsHash',
      'sourceObjectKey', encode(sha256('du_j3'::bytea), 'hex'),
      'checkoutKey', encode(sha256('cs_test_j3'::bytea), 'hex'),
      'paymentKey', encode(sha256('pi_j3'::bytea), 'hex'),
      'chargeKey', encode(sha256('ch_j3'::bytea), 'hex'),
      'disputeKey', encode(sha256('du_j3'::bytea), 'hex'),
      'movementKey', encode(sha256('txn_rest_j3'::bytea), 'hex'),
      'reversalEventId', v_ev_rev,
      'reversalKey', encode(sha256('txn_rev_j3'::bytea), 'hex'),
      'settledReversalKey', encode(sha256('txn_rev_j3'::bytea), 'hex'),
      'refundMinorUnits', '0',
      'fundsReturned', true,
      'paid', true, 'amountMinor', '500', 'currency', 'usd'
    ),
    'cs_test_j3', 'pi_j3'
  );
  RESET ROLE;
  IF v_res->>'state' IS DISTINCT FROM 'paid' OR v_res->>'disposition' IS DISTINCT FROM 'applied' THEN
    RAISE EXCEPTION 'Stripe restoration did not apply cleanly: %', v_res;
  END IF;
  IF (SELECT count(*) FROM app.cosmetic_grant WHERE account_id = v_seller AND cosmetic_id = v_cosmetic_paid) IS DISTINCT FROM 2
     OR (SELECT count(*) FROM app.cosmetic_grant WHERE account_id = v_seller AND cosmetic_id = v_cosmetic_paid AND state = 'revoked') IS DISTINCT FROM 1
     OR (SELECT count(*) FROM app.cosmetic_grant WHERE account_id = v_seller AND cosmetic_id = v_cosmetic_paid AND state = 'active') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Stripe restoration violated immutable grant history (expected 1 revoked + 1 active)!';
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 2 Stripe checkout, webhook replay/conflict guard, paid grant, read_my_purchase(s) + IDOR check, reversal revoke, and immutable restoration verified';

  -- -------------------------------------------------------------------------
  -- 3. Booster Pack Supply -> Exact Math Quote (2100) -> Buy (+Replay) -> Open (+Replay & Seed Privacy)
  -- -------------------------------------------------------------------------
  INSERT INTO app.card_set (id, external_set_ref, name) VALUES (v_set_id, 'j3-set-' || v_set_id::text, 'J3 Economy Set');
  INSERT INTO app.booster_product (id, set_id, name, external_product_ref) VALUES (v_prod_id, v_set_id, 'J3 Play Booster', 'j3-prod-' || v_prod_id::text);
  INSERT INTO app.booster_recipe (id, product_id, revision_ref, evidence_ref) VALUES (v_recipe_id, v_prod_id, 'j3-v1', 'j3:recipe-ev');
  INSERT INTO app.booster_slot (id, recipe_id, slot_key, draws) VALUES (v_slot_id, v_recipe_id, 'rare-slot', 1);

  INSERT INTO app.card_definition (id, oracle_ref, name) VALUES
    (v_def1, 'j3-card-1-' || v_def1::text, 'J3 Mythic Dragon'),
    (v_def2, 'j3-card-2-' || v_def2::text, 'J3 Rare Angel');
  INSERT INTO app.printing (id, definition_id, set_id, external_printing_ref, rarity, finish, image_ref) VALUES
    (v_print1, v_def1, v_set_id, 'j3-p1-' || v_print1::text, 'mythic', 'nonfoil', 'j3:art:1'),
    (v_print2, v_def2, v_set_id, 'j3-p2-' || v_print2::text, 'rare', 'nonfoil', 'j3:art:2');
  INSERT INTO app.booster_slot_card (slot_id, printing_id, weight) VALUES
    (v_slot_id, v_print1, 3),
    (v_slot_id, v_print2, 1);
  INSERT INTO app.asset_definition (id, kind, printing_id) VALUES
    (v_card_asset1, 'card', v_print1),
    (v_card_asset2, 'card', v_print2);

  PERFORM app.qualify_booster_recipe(v_recipe_id, 'sha256:' || repeat('a', 64));
  v_plan_hash := 'sha256:' || encode(sha256(convert_to(v_plan::text, 'UTF8')), 'hex');
  PERFORM app.qualify_booster_opening(v_recipe_id, v_plan, v_plan_hash);
  PERFORM app.publish_supply_window(v_recipe_id, 10::bigint, 10::bigint, 1::bigint, 1::bigint, 'sha256:' || repeat('a', 64), 'j3-win-1', 'baseline', NULL, 'sha256:' || repeat('a', 64), NULL);

  SELECT owned_quantity INTO STRICT v_seller_bal_before
  FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;

  -- Authenticated read_my_pack_quote MUST agree with backend quote_packs on exact math total = 2100 (W=10, N=10, qty=2)
  PERFORM set_config('request.jwt.claims', v_claims_seller, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_pack_quote(v_recipe_id, 2);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res#>>'{data,quote,total}' IS DISTINCT FROM '2100' THEN
    RAISE EXCEPTION 'read_my_pack_quote did not return exact mathematical total 2100: %', v_res;
  END IF;

  SET LOCAL ROLE service_role;
  v_quote := app.quote_packs(v_recipe_id, 2);
  IF v_quote->>'total' IS DISTINCT FROM '2100' THEN
    RAISE EXCEPTION 'quote_packs(qty=2) expected 2100, got %', v_quote;
  END IF;

  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object(
      'kind', 'pack_buy',
      'command', jsonb_build_object(
        'requestId', v_pack_buy_req,
        'recipeId', v_recipe_id,
        'quantity', '2',
        'expectedPolicyId', v_quote->>'policyId',
        'expectedRevision', v_quote->>'revision',
        'expectedTotal', v_quote->>'total'
      )
    )
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'pack_buy failed: %', v_res; END IF;

  -- Replay pack_buy with identical requestId MUST NOT double-debit or double-grant!
  v_res2 := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object(
      'kind', 'pack_buy',
      'command', jsonb_build_object(
        'requestId', v_pack_buy_req,
        'recipeId', v_recipe_id,
        'quantity', '2',
        'expectedPolicyId', v_quote->>'policyId',
        'expectedRevision', v_quote->>'revision',
        'expectedTotal', v_quote->>'total'
      )
    )
  );
  IF v_res2 IS DISTINCT FROM v_res THEN RAISE EXCEPTION 'pack_buy replay mismatch: %', v_res2; END IF;

  -- Buy 1 more pack so Seller has 3 total -> opens 1, leaves 2 unopened packs for Step 4 lowest-ask + listing_cancel test!
  v_quote_extra := app.quote_packs(v_recipe_id, 1);
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object(
      'kind', 'pack_buy',
      'command', jsonb_build_object(
        'requestId', gen_random_uuid(),
        'recipeId', v_recipe_id,
        'quantity', '1',
        'expectedPolicyId', v_quote_extra->>'policyId',
        'expectedRevision', v_quote_extra->>'revision',
        'expectedTotal', v_quote_extra->>'total'
      )
    )
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'pack_buy (3rd pack) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT owned_quantity INTO STRICT v_seller_bal_after
  FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;
  IF (v_seller_bal_before - v_seller_bal_after) IS DISTINCT FROM (2100 + (v_quote_extra->>'total')::numeric) THEN
    RAISE EXCEPTION 'pack_buy coin debit mismatch: expected %, got %',
      (2100 + (v_quote_extra->>'total')::numeric), (v_seller_bal_before - v_seller_bal_after);
  END IF;

  SELECT id INTO STRICT v_pack_asset_def FROM app.asset_definition WHERE recipe_id = v_recipe_id;
  SELECT id INTO STRICT v_pack_inv_id FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_pack_asset_def AND owned_quantity = 3;

  -- Open 1 of the 3 packs + test exact pack_open replay idempotency (must NOT open a 2nd pack!)
  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'pack_open', 'command', jsonb_build_object('requestId', v_pack_open_req, 'inventoryAssetId', v_pack_inv_id))
  );
  v_res2 := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'pack_open', 'command', jsonb_build_object('requestId', v_pack_open_req, 'inventoryAssetId', v_pack_inv_id))
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res2 IS DISTINCT FROM v_res THEN
    RAISE EXCEPTION 'pack_open failed or replay diverged: r1=%, r2=%', v_res, v_res2;
  END IF;
  v_pack_open_id := (v_res#>>'{data,resourceId}')::uuid;

  -- Verify exactly 2 packs remaining AND strictly 1 opened card minted (NO LIMIT 1!)
  IF (SELECT owned_quantity FROM app.inventory_asset WHERE id = v_pack_inv_id) IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'pack_open (+replay) did not leave exactly 2 packs!';
  END IF;
  SELECT asset_definition_id INTO STRICT v_opened_asset_def
  FROM app.inventory_asset
  WHERE owner_id = v_seller_owner AND asset_definition_id IN (v_card_asset1, v_card_asset2) AND owned_quantity = 1;
  IF (SELECT sum(owned_quantity) FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id IN (v_card_asset1, v_card_asset2)) IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'pack_open minted wrong total card count!';
  END IF;

  -- Authenticated read_my_pack_open: owner sees contents without private seed; Buyer is denied (IDOR)!
  PERFORM set_config('request.jwt.claims', v_claims_seller, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_pack_open(v_pack_open_id);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR v_res#>>'{data,outcome,seed}' IS NOT NULL
     OR jsonb_array_length(v_res#>'{data,outcome,contents}') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Authenticated read_my_pack_open invalid or leaked private seed: %', v_res;
  END IF;

  PERFORM set_config('request.jwt.claims', v_claims_buyer, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_pack_open(v_pack_open_id);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY IDOR: Buyer could read Seller pack open receipt: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 3 exact pack quote (2100), pack_buy (+replay), pack_open (+replay, strict 1-card mint), seed privacy & Buyer IDOR denial verified';

  -- -------------------------------------------------------------------------
  -- 4. Marketplace: Fair-Market Band, Lowest-Ask + listing_cancel, Exact 3% Fee & Anonymized Reads
  -- -------------------------------------------------------------------------
  v_pack_assessed := app.assess_asset(v_pack_asset_def);
  v_pack_fair := greatest(50, floor(
    ((v_pack_assessed->'value'->>'numerator')::numeric) / greatest(1, ((v_pack_assessed->'value'->>'denominator')::numeric))
  ));

  -- List 2 unopened packs at different prices: v_list_exp (fair + 10) and v_list_cheap (fair)
  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'listing_create', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(),
      'lot', jsonb_build_object('assetId', v_pack_asset_def, 'quantity', '1'),
      'totalPrice', (v_pack_fair + 10)::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'listing_create (pack exp) failed: %', v_res; END IF;
  v_list_exp := (v_res#>>'{data,resourceId}')::uuid;

  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'listing_create', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(),
      'lot', jsonb_build_object('assetId', v_pack_asset_def, 'quantity', '1'),
      'totalPrice', v_pack_fair::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'listing_create (pack cheap) failed: %', v_res; END IF;
  v_list_cheap := (v_res#>>'{data,resourceId}')::uuid;

  -- Lowest-ask enforcement: Buyer CANNOT buy v_list_exp while v_list_cheap is active!
  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'listing_buy', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_exp, 'expectedRevision', '1', 'expectedTotal', (v_pack_fair + 10)::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR coalesce(v_res#>>'{data,listing}', v_res#>>'{data,restriction}', '') NOT ILIKE '%lowest%' THEN
    RAISE EXCEPTION 'Lowest-ask guard did not block buying higher-priced listing: %', v_res;
  END IF;

  -- Seller cancels v_list_cheap -> hold MUST release and pack available MUST increment by 1!
  RESET ROLE;
  SELECT available INTO STRICT v_avail_before FROM app.asset_availability WHERE inventory_asset_id = v_pack_inv_id;
  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'listing_cancel', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_cheap
    ))
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'listing_cancel failed: %', v_res; END IF;
  SELECT available INTO STRICT v_avail_after FROM app.asset_availability WHERE inventory_asset_id = v_pack_inv_id;
  IF (v_avail_after - v_avail_before) IS DISTINCT FROM 1
     OR (SELECT h.state FROM app.market_listing l JOIN app.asset_hold h ON h.id = l.hold_id WHERE l.id = v_list_cheap) IS DISTINCT FROM 'released' THEN
    RAISE EXCEPTION 'listing_cancel did not release hold or restore availability: before=%, after=%', v_avail_before, v_avail_after;
  END IF;

  -- Now v_list_exp IS the lowest ask -> Buyer buys it cleanly!
  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'listing_buy', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_exp, 'expectedRevision', '1', 'expectedTotal', (v_pack_fair + 10)::text
    ))
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Buying v_list_exp after canceling v_list_cheap failed: %', v_res;
  END IF;

  -- Now test card listing: Day-0 5x fair-market rejection, valid in-band listing, anonymized reads, self-buy/underpay/replay & exact 3% burn fee!
  v_assessed := app.assess_asset(v_opened_asset_def);
  v_fair_price := greatest(50, floor(
    ((v_assessed->'value'->>'numerator')::numeric) / greatest(1, ((v_assessed->'value'->>'denominator')::numeric))
  ));

  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'listing_create', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(),
      'lot', jsonb_build_object('assetId', v_opened_asset_def, 'quantity', '1'),
      'totalPrice', (v_fair_price * 5)::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail'
     OR (coalesce(v_res#>>'{data,restriction}', '') NOT ILIKE '%fair value%'
         AND coalesce(v_res#>>'{data,restriction}', '') NOT ILIKE '%fair-market%') THEN
    RAISE EXCEPTION 'Day-0 seller should hit fair-market band restriction for 5x price: %', v_res;
  END IF;

  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'listing_create', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(),
      'lot', jsonb_build_object('assetId', v_opened_asset_def, 'quantity', '1'),
      'totalPrice', v_fair_price::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'listing_create (card) failed: %', v_res; END IF;
  v_list_card := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  -- Authenticated Buyer reads market & listing (seller identity MUST remain anonymized!)
  PERFORM set_config('request.jwt.claims', v_claims_buyer, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_market(NULL, 8, false);
  v_res2 := app.read_my_market_listing(v_list_card);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR v_res2->>'status' IS DISTINCT FROM 'success'
     OR v_res2#>>'{data,listing,seller}' IS NOT NULL THEN
    RAISE EXCEPTION 'Authenticated market read failed or leaked seller identity: market=%, listing=%', v_res, v_res2;
  END IF;

  -- Self-buy guard (exact fail reason), underpay guard (exact fail reason), then valid buy + replay reject!
  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'listing_buy', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_card, 'expectedRevision', '1', 'expectedTotal', v_fair_price::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR (v_res->'data' ? 'request') OR NOT (v_res->'data' ? 'listing') THEN
    RAISE EXCEPTION 'Self-buy guard returned wrong error shape: %', v_res;
  END IF;

  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'listing_buy', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_card, 'expectedRevision', '1', 'expectedTotal', (v_fair_price - 1)::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR (v_res->'data' ? 'request') OR NOT (v_res->'data' ? 'price' OR v_res->'data' ? 'listing') THEN
    RAISE EXCEPTION 'Underpay guard returned wrong error shape: %', v_res;
  END IF;
  RESET ROLE;

  SELECT owned_quantity INTO STRICT v_seller_bal_before FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;
  SELECT owned_quantity INTO STRICT v_buyer_bal_before FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_coin_def;

  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'listing_buy', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_card, 'expectedRevision', '1', 'expectedTotal', v_fair_price::text
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'listing_buy (card) failed: %', v_res; END IF;

  v_res2 := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'listing_buy', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'listingId', v_list_card, 'expectedRevision', '1', 'expectedTotal', v_fair_price::text
    ))
  );
  IF v_res2->>'status' IS DISTINCT FROM 'fail' OR NOT (v_res2->'data' ? 'listing') THEN
    RAISE EXCEPTION 'Sold listing replay guard returned wrong error shape: %', v_res2;
  END IF;
  RESET ROLE;

  -- Exact 3% burn fee (matching app.marketplace_fee_coins: 0 when unit < 25 else ceil(total * 3 / 100)) & NULL-safe inventory check!
  v_expected_fee := CASE WHEN v_fair_price < 25 THEN 0 ELSE div(v_fair_price * 3 + 99, 100) END;
  SELECT owned_quantity INTO STRICT v_seller_bal_after FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;
  SELECT owned_quantity INTO STRICT v_buyer_bal_after FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_coin_def;
  v_seller_card_qty := coalesce((SELECT owned_quantity FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_opened_asset_def), 0);
  v_buyer_card_qty := coalesce((SELECT owned_quantity FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_opened_asset_def), 0);

  IF v_seller_card_qty IS DISTINCT FROM 0
     OR v_buyer_card_qty IS DISTINCT FROM 1
     OR (v_buyer_bal_before - v_buyer_bal_after) IS DISTINCT FROM v_fair_price
     OR (v_seller_bal_after - v_seller_bal_before) IS DISTINCT FROM (v_fair_price - v_expected_fee)
     OR (SELECT h.state FROM app.market_listing l JOIN app.asset_hold h ON h.id = l.hold_id WHERE l.id = v_list_card) IS DISTINCT FROM 'consumed' THEN
    RAISE EXCEPTION 'Marketplace conservation/3%% fee violated: sCard=%, bCard=%, buyerDebit=%, sellerCredit=%, expectedCredit=% (fee=%)',
      v_seller_card_qty, v_buyer_card_qty, (v_buyer_bal_before - v_buyer_bal_after),
      (v_seller_bal_after - v_seller_bal_before), (v_fair_price - v_expected_fee), v_expected_fee;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 4 marketplace fair-market band, lowest-ask + listing_cancel hold release, anonymized reads, self-buy/underpay/replay guards, and exact 3%% fee conservation verified';

  -- -------------------------------------------------------------------------
  -- 5. Direct P2P Trade: Real Social Friendship + Day-0 Anti-RMT Unbalanced Gift Guard + Balanced Card-for-Coins Swap
  -- -------------------------------------------------------------------------
  -- Establish friendship via real app.execute_social_command (contact_allowed requires friendship!)
  SET LOCAL ROLE service_role;
  v_res := app.execute_social_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'friendship', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'otherAccountId', v_buyer, 'action', 'request'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'friendship request failed: %', v_res; END IF;
  v_res := app.execute_social_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'friendship', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'otherAccountId', v_seller, 'action', 'accept'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'friendship accept failed: %', v_res; END IF;

  -- 5a. Unbalanced gift from Buyer -> Seller (giving card for 0 coins) MUST be blocked at accept for Day-0 accounts,
  --     and canceling it MUST release the held card!
  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'trade_create', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(),
      'recipientId', v_seller,
      'give', jsonb_build_array(jsonb_build_object('assetId', v_opened_asset_def, 'quantity', '1')),
      'request', '[]'::jsonb
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'trade_create (gift) failed: %', v_res; END IF;
  v_gift_trade_id := (v_res#>>'{data,resourceId}')::uuid;

  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'trade_response', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'tradeId', v_gift_trade_id, 'action', 'accept'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res#>>'{data,value}' IS DISTINCT FROM 'uneven_trade' THEN
    RAISE EXCEPTION 'Day-0 unbalanced P2P gift trade was not blocked by anti-RMT restriction: %', v_res;
  END IF;

  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'trade_response', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'tradeId', v_gift_trade_id, 'action', 'cancel'
    ))
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (SELECT h.state FROM app.trade_offer t JOIN app.asset_hold h ON h.id = t.sender_hold_id WHERE t.id = v_gift_trade_id) IS DISTINCT FROM 'released' THEN
    RAISE EXCEPTION 'Canceling gift trade did not release sender hold: %', v_res;
  END IF;

  -- 5b. Balanced P2P trade: Buyer trades card back to Seller for v_fair_price coins (+replay & authenticated read_my_trade)!
  SELECT owned_quantity INTO STRICT v_seller_bal_before FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;
  SELECT owned_quantity INTO STRICT v_buyer_bal_before FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_coin_def;

  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'trade_create', 'command', jsonb_build_object(
      'requestId', v_trade_req,
      'recipientId', v_seller,
      'give', jsonb_build_array(jsonb_build_object('assetId', v_opened_asset_def, 'quantity', '1')),
      'request', jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_fair_price::text))
    ))
  );
  v_res2 := app.execute_economy_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'trade_create', 'command', jsonb_build_object(
      'requestId', v_trade_req,
      'recipientId', v_seller,
      'give', jsonb_build_array(jsonb_build_object('assetId', v_opened_asset_def, 'quantity', '1')),
      'request', jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_fair_price::text))
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res2 IS DISTINCT FROM v_res THEN
    RAISE EXCEPTION 'Balanced trade_create failed or replay diverged: r1=%, r2=%', v_res, v_res2;
  END IF;
  v_trade_id := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_claims_seller, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_trade(v_trade_id);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res#>>'{data,trade,state}' IS DISTINCT FROM 'offered' THEN
    RAISE EXCEPTION 'Authenticated read_my_trade failed: %', v_res;
  END IF;

  SET LOCAL ROLE service_role;
  v_res := app.execute_economy_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'trade_response', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'tradeId', v_trade_id, 'action', 'accept'
    ))
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Balanced trade_response(accept) failed: %', v_res;
  END IF;

  SELECT owned_quantity INTO STRICT v_seller_bal_after FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;
  SELECT owned_quantity INTO STRICT v_buyer_bal_after FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_coin_def;
  v_seller_card_qty := coalesce((SELECT owned_quantity FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_opened_asset_def), 0);
  v_buyer_card_qty := coalesce((SELECT owned_quantity FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_opened_asset_def), 0);

  IF v_seller_card_qty IS DISTINCT FROM 1
     OR v_buyer_card_qty IS DISTINCT FROM 0
     OR (v_seller_bal_before - v_seller_bal_after) IS DISTINCT FROM v_fair_price
     OR (v_buyer_bal_after - v_buyer_bal_before) IS DISTINCT FROM v_fair_price
     OR (SELECT h.state FROM app.trade_offer t JOIN app.asset_hold h ON h.id = t.sender_hold_id WHERE t.id = v_trade_id) IS DISTINCT FROM 'consumed' THEN
    RAISE EXCEPTION 'Direct P2P trade conservation violated: sCard=%, bCard=%, sDebit=%, bCredit=%',
      v_seller_card_qty, v_buyer_card_qty, (v_seller_bal_before - v_seller_bal_after), (v_buyer_bal_after - v_buyer_bal_before);
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 5 direct P2P trade anti-RMT gift block + cancel hold release, balanced card-for-coins swap (+replay & read_my_trade), and exact conservation verified';

  -- -------------------------------------------------------------------------
  -- 6. Predictions: Live Price-Improvement Matching, Partial cancel_order, Authenticated Reads & YES/NO/VOID Resolution
  -- -------------------------------------------------------------------------
  SELECT id INTO STRICT v_s_coin_inv FROM app.inventory_asset WHERE owner_id = v_seller_owner AND asset_definition_id = v_coin_def;
  SELECT id INTO STRICT v_b_coin_inv FROM app.inventory_asset WHERE owner_id = v_buyer_owner AND asset_definition_id = v_coin_def;

  -- 6a. Live open market: Seller YES @ 60 x 3 + Buyer NO @ 50 x 2 -> 2 matched at 120/80 (price improvement for NO!)
  --     + Seller cancels unfilled 3rd contract releasing +60 hold; Buyer canceling filled NO order FAILS!
  INSERT INTO app.prediction_market (
    id, creator_id, printing_id, price_metric_ref, target_usd_decimal, condition,
    deadline, trading_closes_at, observation_starts_at, sampling_policy_ref,
    terminal_slot_ref, rules_revision, payout_coins, next_order_sequence, state
  ) VALUES (
    v_market_open, v_seller, v_print1, 'scryfall:usd', '10.00', 'reached_by',
    app.price_slot_start(v_future_date) + interval '1 hour',
    clock_timestamp() + interval '1 hour',
    app.price_slot_start(v_future_date),
    'scryfall-daily-12-13-utc-v1',
    to_char(v_future_date, 'YYYY-MM-DD'), 'scryfall-sampled-gte-v1', 100, 1, 'open'
  );

  SELECT available INTO STRICT v_avail_before FROM app.asset_availability WHERE inventory_asset_id = v_s_coin_inv;

  SET LOCAL ROLE service_role;
  v_res := app.execute_prediction_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'place_order', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'marketId', v_market_open, 'side', 'yes', 'limitCost', '60', 'quantity', '3'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'place_order (YES x3) failed: %', v_res; END IF;
  v_ord_open_yes := (v_res#>>'{data,resourceId}')::uuid;

  v_res := app.execute_prediction_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'place_order', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'marketId', v_market_open, 'side', 'no', 'limitCost', '50', 'quantity', '2'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'place_order (NO @ 50 x2) failed: %', v_res; END IF;
  v_ord_open_no := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  -- Assert exact price-improvement match (YES=120, NO=80 instead of 100) AND Seller held=180 before cancel!
  IF (SELECT count(*) FROM app.prediction_pair
      WHERE market_id = v_market_open AND quantity = 2 AND fixed_payout_coins = 100
        AND yes_actual_cost_coins = 120 AND no_actual_cost_coins = 80) IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Prediction YES @ 60 x3 and NO @ 50 x2 failed price-improvement match (120/80)!';
  END IF;
  SELECT available INTO STRICT v_avail_after FROM app.asset_availability WHERE inventory_asset_id = v_s_coin_inv;
  IF (v_avail_before - v_avail_after) IS DISTINCT FROM 180 THEN
    RAISE EXCEPTION 'Expected Seller available reduced by 180, got %', (v_avail_before - v_avail_after);
  END IF;

  -- Seller cancels remaining unfilled 1 contract -> +60 released (net hold = 120); Buyer canceling filled NO order FAILS!
  SET LOCAL ROLE service_role;
  v_res := app.execute_prediction_command(
    v_seller_sub, v_seller_sess,
    jsonb_build_object('kind', 'cancel_order', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'orderId', v_ord_open_yes
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Partial cancel_order failed: %', v_res; END IF;

  v_res := app.execute_prediction_command(
    v_buyer_sub, v_buyer_sess,
    jsonb_build_object('kind', 'cancel_order', 'command', jsonb_build_object(
      'requestId', gen_random_uuid(), 'orderId', v_ord_open_no
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Filled NO order must NOT be cancelable: %', v_res;
  END IF;
  RESET ROLE;

  SELECT available INTO STRICT v_avail_after FROM app.asset_availability WHERE inventory_asset_id = v_s_coin_inv;
  IF (v_avail_before - v_avail_after) IS DISTINCT FROM 120 THEN
    RAISE EXCEPTION 'Partial cancel_order did not shrink Seller hold from 180 to 120 (net delta=%)', (v_avail_before - v_avail_after);
  END IF;

  -- Authenticated prediction read facades (market book + Seller orders + Seller positions)
  PERFORM set_config('request.jwt.claims', v_claims_seller, true);
  SET LOCAL ROLE authenticated;
  IF app.read_my_prediction_market(v_market_open)->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(app.read_my_prediction_orders(v_market_open, NULL, 8)#>'{data,items}') IS DISTINCT FROM 1
     OR jsonb_array_length(app.read_my_prediction_positions(v_market_open, NULL, 8)#>'{data,items}') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Authenticated read_my_prediction_* facades failed!';
  END IF;
  RESET ROLE;

  -- 6b. Closed markets at disjoint ancient dates: YES-wins ($12.50 -> +80/-80), NO-wins ($9.99 -> -120/+120), VOID (null -> 0/0)!
  v_case_dates := ARRAY[v_slot_yes, v_slot_no, v_slot_void];
  v_case_prices := ARRAY['12.50', '9.99', NULL];
  v_case_outcomes := ARRAY['yes', 'no', 'void'];
  v_case_yes_deltas := ARRAY[80::numeric, -120::numeric, 0::numeric];
  v_case_no_deltas := ARRAY[-80::numeric, 120::numeric, 0::numeric];
  v_case_hold_states := ARRAY['consumed', 'consumed', 'released'];

  FOR v_case_idx IN 1..3 LOOP
    v_market_id := gen_random_uuid();
    v_ord_yes := gen_random_uuid();
    v_ord_no := gen_random_uuid();
    v_hold_yes := gen_random_uuid();
    v_hold_no := gen_random_uuid();
    v_op_yes := gen_random_uuid();
    v_op_no := gen_random_uuid();
    v_op_match := gen_random_uuid();
    v_pair_id := gen_random_uuid();

    v_slot_text := to_char(v_case_dates[v_case_idx], 'YYYY-MM-DD');
    v_slot_data := jsonb_build_object(
      'version', 'scryfall-slot-v1',
      'slot', v_slot_text,
      'state', 'valid',
      'source', 'scryfall:all_cards',
      'hash', 'sha256:' || encode(sha256(convert_to('j3-slot-' || v_slot_text, 'UTF8')), 'hex'),
      'artifactRef', 'prices/scryfall/' || v_slot_text || '.jsonl.gz',
      'recordCount', '1',
      'downloadUri', 'https://data.scryfall.io/all-cards/all-cards-' || v_slot_text || '.json',
      'acquiredAt', app.price_slot_start(v_case_dates[v_case_idx]) + interval '10 minutes',
      'sourceUpdatedAt', app.price_slot_start(v_case_dates[v_case_idx]) - interval '1 hour'
    );

    -- Historical Scryfall daily-slot & pre-cutoff matched pair fixture (matching prediction_resolution.rs:38-105)
    SET LOCAL session_replication_role = 'replica';
    INSERT INTO app.command_receipt (principal_key, request_ref, scope, target_ref, payload_hash, state, result_ref)
    VALUES (
      'collector:scryfall-v1', v_slot_text, 'price_slot', v_slot_text,
      encode(sha256(convert_to(v_slot_data::text, 'UTF8')), 'hex'), 'accepted', v_slot_data::text
    ) RETURNING id INTO v_slot_receipt_id;

    INSERT INTO app.prediction_market (
      id, creator_id, printing_id, price_metric_ref, target_usd_decimal, condition,
      deadline, trading_closes_at, observation_starts_at, sampling_policy_ref,
      terminal_slot_ref, rules_revision, payout_coins, next_order_sequence, state
    ) VALUES (
      v_market_id, v_seller, v_print1, 'scryfall:usd', '10.00', 'at_deadline',
      app.price_slot_start(v_case_dates[v_case_idx]) + interval '1 hour',
      app.price_slot_start(v_case_dates[v_case_idx]) - interval '1 hour',
      app.price_slot_start(v_case_dates[v_case_idx]),
      'scryfall-daily-12-13-utc-v1',
      v_slot_text, 'scryfall-sampled-gte-v1', 100, 3, 'closed'
    );

    INSERT INTO app.ledger_operation (id, kind, source_ref, source_scope, actor_account_id, created_at, state) VALUES
      (v_op_yes, 'prediction_order', v_ord_yes::text, 'prediction_order', v_seller, clock_timestamp(), 'committed'),
      (v_op_no, 'prediction_order', v_ord_no::text, 'prediction_order', v_buyer, clock_timestamp(), 'committed'),
      (v_op_match, 'prediction_match', v_pair_id::text, 'prediction_match', v_buyer, clock_timestamp(), 'committed');
    INSERT INTO app.asset_hold (id, owner_id, purpose, commitment_ref, state, operation_id) VALUES
      (v_hold_yes, v_seller_owner, 'prediction', v_ord_yes::text, 'held', v_op_yes),
      (v_hold_no, v_buyer_owner, 'prediction', v_ord_no::text, 'held', v_op_no);
    INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity) VALUES
      (v_hold_yes, v_s_coin_inv, 120),
      (v_hold_no, v_b_coin_inv, 80);
    INSERT INTO app.prediction_order (id, market_id, account_id, hold_id, side, limit_cost_coins, quantity, filled_quantity, accepted_sequence, state, accepted_at) VALUES
      (v_ord_yes, v_market_id, v_seller, v_hold_yes, 'yes', 60, 2, 2, 1, 'filled', app.price_slot_start(v_case_dates[v_case_idx]) - interval '2 hours'),
      (v_ord_no, v_market_id, v_buyer, v_hold_no, 'no', 40, 2, 2, 2, 'filled', app.price_slot_start(v_case_dates[v_case_idx]) - interval '2 hours');
    INSERT INTO app.prediction_pair (id, market_id, yes_order_id, no_order_id, quantity, fixed_payout_coins, yes_actual_cost_coins, no_actual_cost_coins, match_operation_id, matched_at)
    VALUES (v_pair_id, v_market_id, v_ord_yes, v_ord_no, 2, 100, 120, 80, v_op_match, app.price_slot_start(v_case_dates[v_case_idx]) - interval '90 minutes');
    SET LOCAL session_replication_role = 'origin';

    SELECT owned_quantity INTO STRICT v_yes_before FROM app.inventory_asset WHERE id = v_s_coin_inv;
    SELECT owned_quantity INTO STRICT v_no_before FROM app.inventory_asset WHERE id = v_b_coin_inv;

    SET LOCAL ROLE service_role;
    v_obs_id := app.record_prediction_observation(
      v_market_id,
      v_slot_receipt_id,
      jsonb_build_object(
        'object', 'card',
        'id', 'j3-p1-' || v_print1::text,
        'finishes', jsonb_build_array('nonfoil'),
        'prices', jsonb_build_object('usd', v_case_prices[v_case_idx])
      )
    );
    IF v_obs_id IS NULL THEN RAISE EXCEPTION 'record_prediction_observation returned null at case %', v_case_idx; END IF;
    v_res := app.resolve_prediction(v_market_id);
    v_res2 := app.resolve_prediction(v_market_id);
    RESET ROLE;

    IF v_res->>'outcome' IS DISTINCT FROM v_case_outcomes[v_case_idx] OR v_res2 IS DISTINCT FROM v_res THEN
      RAISE EXCEPTION 'resolve_prediction case % failed or replay diverged: r1=%, r2=%', v_case_idx, v_res, v_res2;
    END IF;

    SELECT owned_quantity INTO STRICT v_yes_after FROM app.inventory_asset WHERE id = v_s_coin_inv;
    SELECT owned_quantity INTO STRICT v_no_after FROM app.inventory_asset WHERE id = v_b_coin_inv;

    -- Assert exact zero-inflation conservation + hold/order/market terminal states + double-entry ledger sum = 0!
    IF (v_yes_after - v_yes_before) IS DISTINCT FROM v_case_yes_deltas[v_case_idx]
       OR (v_no_after - v_no_before) IS DISTINCT FROM v_case_no_deltas[v_case_idx]
       OR ((v_yes_after - v_yes_before) + (v_no_after - v_no_before)) IS DISTINCT FROM 0
       OR (SELECT state FROM app.prediction_market WHERE id = v_market_id) IS DISTINCT FROM 'resolved'
       OR (SELECT state FROM app.asset_hold WHERE id = v_hold_yes) IS DISTINCT FROM v_case_hold_states[v_case_idx]
       OR (SELECT state FROM app.asset_hold WHERE id = v_hold_no) IS DISTINCT FROM v_case_hold_states[v_case_idx]
       OR EXISTS (SELECT 1 FROM app.prediction_order WHERE market_id = v_market_id AND state IS DISTINCT FROM 'settled') THEN
      RAISE EXCEPTION 'Prediction case % (%): conservation or terminal state violated: yesDelta=%, noDelta=%',
        v_case_idx, v_case_outcomes[v_case_idx], (v_yes_after - v_yes_before), (v_no_after - v_no_before);
    END IF;

    SELECT coalesce(sum(CASE WHEN direction = 'credit' THEN quantity ELSE -quantity END), 0)
    INTO v_net_posting
    FROM app.ledger_posting p
    JOIN app.ledger_operation o ON o.id = p.operation_id
    WHERE o.kind = 'prediction_settlement' AND o.source_ref = v_market_id::text;
    IF v_net_posting IS DISTINCT FROM 0 THEN
      RAISE EXCEPTION 'Prediction settlement ledger_posting not zero-sum for case %: net=%', v_case_idx, v_net_posting;
    END IF;
  END LOOP;

  -- Global conservation invariant across the entire DB: zero negative owned OR available inventory!
  IF EXISTS (SELECT 1 FROM app.inventory_asset WHERE owned_quantity < 0)
     OR EXISTS (SELECT 1 FROM app.asset_availability WHERE available < 0) THEN
    RAISE EXCEPTION 'Global inventory invariant violated: negative owned_quantity or available balance detected!';
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 6 prediction price-improvement matching, partial cancel_order, authenticated reads, YES/NO/VOID resolutions (+replay), ledger zero-sum & non-negative availability verified';
END $journey3$;
