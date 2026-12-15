-- Simplify trade_restricted account rules & make lowest-ask buying universal:
--
-- Universal rule (all accounts):
--   - Direct marketplace listing purchases must buy at the lowest active ask price.
--
-- Trade-restricted accounts (until 7 days + 25 matchmade Collection PvP games + 10 opponents):
--   1. Marketplace selling: max 5 active listings; unit price within 60% to 140% of assessed fair value.
--   2. Direct trades & trade rooms: fair-value band of 60% to 140%.
--   3. Predictions: max 5 open prediction orders at a time.
--   4. Hosted tables: cannot charge an extra entry fee.
--
-- Removed from trade_restricted:
--   - All marketplace buying & buy-order daily caps / price bands / rarity ceilings
--   - Daily 2,500 marketplace sell cap
--   - Daily 500 prediction exposure cap and maturity gate on publishing predictions
--   - Maturity gates on Ante, League scheduled events, Swiss tournaments, Limited pods,
--     direct trade offers, and host-inventory table prizes.

BEGIN;

-- 1. Trade fairness band: 60% to 140% (3 * in <= 5 * out <= 7 * in)
CREATE OR REPLACE FUNCTION app.value_outgoing_allowed(p_out app.exact_value, p_in app.exact_value)
RETURNS boolean
LANGUAGE sql IMMUTABLE STRICT SET search_path = '' AS $$
  SELECT
    3 * (p_in).numerator * (p_out).denominator <= 5 * (p_out).numerator * (p_in).denominator
    AND 5 * (p_out).numerator * (p_in).denominator <= 7 * (p_in).numerator * (p_out).denominator
$$;

-- 2. Universal lowest-ask check on direct listing buys; 60%-140% fair-value band on restricted buy orders
CREATE OR REPLACE FUNCTION app.check_restricted_market_buy(
  p_buyer uuid,
  p_asset uuid,
  p_unit_price numeric,
  p_order_total numeric,
  p_require_lowest_ask boolean
) RETURNS text
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  lowest_ask numeric;
BEGIN
  IF p_require_lowest_ask THEN
    SELECT min(div(l.total_price_coins + l.quantity - 1, l.quantity)) INTO lowest_ask
    FROM app.market_listing l
    WHERE l.asset_definition_id = p_asset
      AND l.state = 'listed'
      AND l.remaining_quantity > 0;
    IF lowest_ask IS NOT NULL AND p_unit_price > lowest_ask THEN
      RETURN 'must purchase at the lowest available ask price';
    END IF;
    RETURN NULL;
  END IF;

  -- Placing a buy order (only invoked when buyer_restricted): enforce 60%-140% fair-value band.
  RETURN app.check_restricted_sell_price(p_asset, p_unit_price);
END $$;

-- 3. Shared 60% to 140% fair-value sell-price band for trade-restricted accounts
CREATE OR REPLACE FUNCTION app.check_restricted_sell_price(
  p_asset uuid,
  p_unit_price numeric
) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  mature_sales bigint := 0;
  mature_pairs bigint := 0;
  median_price numeric;
  ref_price numeric;
  v_assessed jsonb;
  v_num numeric;
  v_den numeric;
  band_low numeric;
  band_high numeric;
BEGIN
  SELECT
    count(*),
    count(DISTINCT least(f.buyer_id, f.seller_id)::text || ':' || greatest(f.buyer_id, f.seller_id)::text),
    percentile_cont(0.5) WITHIN GROUP (ORDER BY f.unit_price_coins)
  INTO mature_sales, mature_pairs, median_price
  FROM app.market_fill f
  WHERE f.asset_definition_id = p_asset
    AND f.filled_at >= clock_timestamp() - interval '30 days'
    AND NOT f.buyer_restricted
    AND NOT f.seller_restricted;

  IF mature_sales >= 10 AND mature_pairs >= 5 AND median_price IS NOT NULL AND median_price > 0 THEN
    ref_price := median_price;
  ELSE
    BEGIN
      v_assessed := app.assess_asset(p_asset);
      v_num := (v_assessed->'value'->>'numerator')::numeric;
      v_den := greatest(1, (v_assessed->'value'->>'denominator')::numeric);
      ref_price := v_num / v_den;
    EXCEPTION WHEN OTHERS THEN
      ref_price := NULL;
    END;
  END IF;

  IF ref_price IS NOT NULL AND ref_price > 0 THEN
    band_low := greatest(1, floor(ref_price * 0.60));
    band_high := greatest(1, ceil(ref_price * 1.40));
    IF p_unit_price < band_low OR p_unit_price > band_high THEN
      RETURN 'price is outside the fair-market band for new accounts';
    END IF;
  END IF;

  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.check_restricted_sell_price(uuid, numeric)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.check_restricted_sell_price(uuid, numeric)
  TO service_role;

-- 4. Trade-restricted marketplace selling: max 5 active listings + 60%-140% price band (no daily cap)
CREATE OR REPLACE FUNCTION app.check_restricted_market_sell(
  p_seller uuid,
  p_asset uuid,
  p_unit_price numeric,
  p_order_total numeric
) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  active_listings bigint := 0;
BEGIN
  SELECT count(*)
  INTO active_listings
  FROM app.market_listing l
  WHERE l.seller_id = p_seller
    AND l.state = 'listed'
    AND l.remaining_quantity > 0;

  IF active_listings >= 5 THEN
    RETURN 'new accounts may have at most 5 active listings';
  END IF;

  RETURN app.check_restricted_sell_price(p_asset, p_unit_price);
END $$;

-- 5. Trade-restricted predictions: max 5 open prediction orders (no daily exposure cap)
CREATE OR REPLACE FUNCTION app.check_restricted_prediction_order(
  p_actor uuid,
  p_order_cost numeric
) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  open_orders bigint := 0;
BEGIN
  SELECT count(*)
  INTO open_orders
  FROM app.prediction_order o
  WHERE o.account_id = p_actor
    AND o.state = 'open';

  IF open_orders >= 5 THEN
    RETURN 'new accounts may hold at most 5 open prediction orders';
  END IF;

  RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION app.accept_ante_terms(p_commitment uuid, p_seat uuid, p_expected numeric, p_hash text, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  c app.ante_commitment;
  m app.match;
  seat app.match_seat;
  receipt app.command_receipt;
  actors uuid[];
  accepted_ids uuid[];
  fingerprint text;
  seat_count bigint;
  stakes_count bigint;
  ai_seat_count bigint;
  stake app.ante_stake;
  own_value app.exact_value;
  assessment jsonb;
  bundle jsonb;
  all_assets uuid[];
  coin uuid;
  policy uuid;
  values_source jsonb;
  operation uuid;
  failure jsonb;
  rejected boolean := false;
  day_key text;
  format_key text;
  human_ante_coins numeric;
  ai_ante_coins numeric;
  human_account_id uuid;
  ai_bucket app.ai_win_bucket;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante acceptance requires read committed retry';
  END IF;
  IF p_commitment IS NULL OR p_seat IS NULL OR p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
  OR p_expected IS NULL OR p_expected::text !~ '^(0|[1-9][0-9]{0,77})$' OR p_hash IS NULL OR p_hash !~ '^[0-9a-f]{64}$' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid ante acceptance source';
  END IF;
  fingerprint := app.auth_json_hash(jsonb_build_object('commitment', p_commitment, 'seat', p_seat, 'basis', p_expected::text, 'termsHash', p_hash));
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES ('ante-seat:' || p_seat::text, 'ante_accept_v1', p_commitment::text, p_request::text, fingerprint, 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'ante-seat:' || p_seat::text AND scope = 'ante_accept_v1' AND request_ref = p_request::text FOR UPDATE;
    IF receipt.payload_hash <> fingerprint OR receipt.target_ref <> p_commitment::text THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ante acceptance source terms changed';
    END IF;
    IF receipt.state = 'pending' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante acceptance pending'; END IF;
    RETURN receipt.response_payload;
  END IF;

  SELECT * INTO c FROM app.ante_commitment WHERE id = p_commitment;
  SELECT array_agg(DISTINCT id ORDER BY id) INTO actors FROM (
    SELECT account_id id FROM app.match_seat WHERE match_id = c.match_id AND account_id IS NOT NULL
    UNION SELECT sponsor_id FROM app.match_seat WHERE match_id = c.match_id AND sponsor_id IS NOT NULL
  ) participants;
  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
  SELECT * INTO m FROM app.match WHERE id = c.match_id FOR NO KEY UPDATE;
  SELECT * INTO c FROM app.ante_commitment WHERE id = p_commitment FOR NO KEY UPDATE;
  SELECT * INTO seat FROM app.match_seat WHERE id = p_seat AND match_id = m.id;
  IF c.id IS NULL OR seat.id IS NULL OR c.state <> 'offered' OR c.terms IS NULL OR c.terms_revision <> p_expected OR c.terms_hash <> p_hash OR m.state <> 'ready'
  OR NOT EXISTS (SELECT 1 FROM app.game WHERE id = m.reserved_game_id AND game_index = 0 AND state = 'reserved')
  OR EXISTS (SELECT 1 FROM unnest(actors) a WHERE NOT EXISTS (SELECT 1 FROM app.account WHERE id = a AND state = 'active')) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('terms', 'unavailable or stale ante agreement'));
  END IF;

  SELECT count(*) INTO seat_count FROM app.match_seat WHERE match_id = m.id;
  SELECT array_agg(id ORDER BY id) INTO accepted_ids FROM (SELECT DISTINCT unnest(c.accepted_seat_ids || ARRAY[p_seat]) id) accepted;
  IF cardinality(accepted_ids) <> seat_count THEN
    UPDATE app.ante_commitment SET accepted_seat_ids = accepted_ids WHERE id = c.id;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', c.id, 'state', 'offered', 'termsRevision', c.terms_revision::text));
  END IF;

  BEGIN
    SELECT count(*) INTO stakes_count FROM app.ante_stake WHERE commitment_id = c.id;
    -- All Ante (Human and AI) requires mature accounts and every seat staking positively (no own_turns floor).
    IF stakes_count > 0 THEN
      IF stakes_count <> seat_count THEN
        failure := jsonb_build_object('stakes', 'every seat must provide a positive ante stake');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      -- Disable Ante on rooms using shared host lent decks or custom cards.
      IF m.room_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM app.room r
        WHERE r.id = m.room_id AND (coalesce(r.share_host_decks, false) OR coalesce(r.allow_custom_cards, false))
      ) THEN
        failure := jsonb_build_object('decks', 'ante is disabled when lent host decks or custom cards are enabled');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
    END IF;

    policy := app.lock_valuation_catalogue(false);
    SELECT array_agg(DISTINCT i.asset_definition_id ORDER BY i.asset_definition_id) INTO all_assets
    FROM app.ante_stake s JOIN app.hold_line l ON l.hold_id = s.hold_id JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    WHERE s.commitment_id = c.id;
    PERFORM app.lock_assessment_products(coalesce(all_assets, '{}'::uuid[]));

    FOR stake IN SELECT * FROM app.ante_stake WHERE commitment_id = c.id ORDER BY match_seat_id FOR NO KEY UPDATE LOOP
      IF stake.funding_kind = 'owned_assets' THEN
        IF NOT EXISTS (SELECT 1 FROM app.asset_hold WHERE id = stake.hold_id AND state = 'held' FOR SHARE) THEN
          failure := jsonb_build_object('assets', 'ante reservation unavailable');
          RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
        END IF;
        SELECT jsonb_agg(jsonb_build_object('assetId', i.asset_definition_id, 'quantity', l.quantity::text) ORDER BY i.asset_definition_id)
        INTO bundle FROM app.hold_line l JOIN app.inventory_asset i ON i.id = l.inventory_asset_id WHERE l.hold_id = stake.hold_id;
      ELSE
        SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key = 'coin';
        bundle := jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', stake.estimated_value_coins::text));
      END IF;
      assessment := app.assess_bundle(bundle);
      own_value := app.value_make((assessment->'total'->>'numerator')::numeric, (assessment->'total'->>'denominator')::numeric);
      UPDATE app.ante_stake
      SET value_numerator = own_value.numerator, value_denominator = own_value.denominator,
          estimated_value_coins = div(own_value.numerator + own_value.denominator - 1, own_value.denominator),
          valuation_policy_id = policy, bundle_assessment = assessment
      WHERE id = stake.id;
    END LOOP;

    day_key := to_char(m.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD');

    -- AI Ante hardening: 1v1 fair formats, pinned ai_tier='normal', exact 1:1 coin match <= 200,
    -- and Free/Patreon-identical 600 coins/day + 3 matches/day counter.
    SELECT count(*) INTO ai_seat_count FROM app.match_seat WHERE match_id = m.id AND controller_kind = 'ai';
    IF stakes_count > 0 AND ai_seat_count > 0 THEN
      SELECT lower(f.key) INTO format_key FROM app.format f WHERE f.id = m.format_id;
      IF seat_count <> 2 OR ai_seat_count <> 1 OR format_key NOT IN ('standard', 'pioneer', 'pauper', 'modern') THEN
        failure := jsonb_build_object('aiAnte', 'AI ante requires a 1v1 match in Standard, Pioneer, Pauper, or Modern');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      IF EXISTS (SELECT 1 FROM app.match_seat WHERE match_id = m.id AND controller_kind = 'ai' AND ai_tier <> 'normal') THEN
        failure := jsonb_build_object('aiAnte', 'AI ante is pinned to normal competitive AI tier');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      IF EXISTS (
        SELECT 1 FROM app.match_seat ms
        JOIN app.deck_revision dr ON dr.id = ms.source_revision_id
        JOIN app.deck d ON d.id = dr.deck_id
        WHERE ms.match_id = m.id AND ms.controller_kind = 'ai' AND d.source_kind <> 'system_pool'
      ) THEN
        failure := jsonb_build_object('aiAnte', 'AI ante requires randomized hidden system_pool decks');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      SELECT s.estimated_value_coins, ms.account_id INTO human_ante_coins, human_account_id
      FROM app.ante_stake s JOIN app.match_seat ms ON ms.id = s.match_seat_id
      WHERE s.commitment_id = c.id AND ms.controller_kind = 'human';
      SELECT s.estimated_value_coins INTO ai_ante_coins
      FROM app.ante_stake s JOIN app.match_seat ms ON ms.id = s.match_seat_id
      WHERE s.commitment_id = c.id AND ms.controller_kind = 'ai';
      IF human_ante_coins IS NULL OR ai_ante_coins IS NULL OR human_ante_coins <> ai_ante_coins OR human_ante_coins > 200 THEN
        failure := jsonb_build_object('aiAnte', 'AI ante requires an exact 1:1 coin stake up to 200 coins');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      -- Enforce coin-only human stake on AI Ante (prevents bulk-card-to-coin liquidation).
      IF EXISTS (
        SELECT 1 FROM app.ante_stake s
        JOIN app.match_seat ms ON ms.id = s.match_seat_id
        WHERE s.commitment_id = c.id AND ms.controller_kind = 'human'
          AND (
            s.funding_kind <> 'owned_assets'
            OR (SELECT count(*) FROM app.hold_line hl WHERE hl.hold_id = s.hold_id) <> 1
            OR NOT EXISTS (
              SELECT 1 FROM app.hold_line hl
              JOIN app.inventory_asset ia ON ia.id = hl.inventory_asset_id
              JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
              WHERE hl.hold_id = s.hold_id
                AND ad.kind = 'coin' AND ad.currency_key = 'coin'
                AND hl.quantity = ai_ante_coins
            )
          )
      ) THEN
        failure := jsonb_build_object('aiAnte', 'AI ante human stake must be coins only matching the exact AI coin stake');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      INSERT INTO app.ai_win_bucket(account_id, utc_day, won_coins, matches_played, revision)
      VALUES (human_account_id, day_key, 0, 0, 0) ON CONFLICT (account_id, utc_day) DO NOTHING;
      SELECT * INTO STRICT ai_bucket FROM app.ai_win_bucket
      WHERE account_id = human_account_id AND utc_day = day_key FOR NO KEY UPDATE;
      IF ai_bucket.matches_played >= 3 OR ai_bucket.won_coins + ai_ante_coins > 600 THEN
        failure := jsonb_build_object('aiAnte', 'AI ante daily limit reached (max 3 matches and 600 coins per UTC day)');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      UPDATE app.ai_win_bucket SET matches_played = matches_played + 1, revision = revision + 1 WHERE id = ai_bucket.id;
    END IF;

    IF EXISTS (
      SELECT 1 FROM app.ai_loss_exposure x JOIN app.ai_loss_bucket b ON b.id = x.bucket_id
      WHERE x.commitment_id = c.id
        AND (x.state <> 'reserved' OR b.utc_day <> day_key OR x.reserved_coins <> (SELECT coalesce(sum(s.estimated_value_coins), 0) FROM app.ante_stake s WHERE s.ai_exposure_id = x.id))
    ) THEN
      failure := jsonb_build_object('allowance', 'AI exposure differs from accepted start-day stakes');
      RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
    END IF;
    IF app.ante_terms_manifest(c.id) IS DISTINCT FROM c.terms THEN
      failure := jsonb_build_object('terms', 'ante asset sources changed');
      RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
    END IF;

    SELECT jsonb_build_object('version', 'ante-valuations-v1', 'stakes', coalesce(jsonb_agg(jsonb_build_object('seatId', s.match_seat_id, 'assessment', s.bundle_assessment) ORDER BY s.match_seat_id), '[]'::jsonb))
    INTO values_source FROM app.ante_stake s WHERE commitment_id = c.id;
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, created_at, state)
    VALUES ('ante_commit', c.id::text, 'ante_commit_v1', clock_timestamp(), 'pending') RETURNING id INTO operation;
    UPDATE app.ante_commitment
    SET state = CASE WHEN stakes_count = 0 THEN 'canceled' ELSE 'committed' END,
        accepted_seat_ids = accepted_ids, accepted_at = clock_timestamp(), start_day_utc = day_key,
        valuation_snapshot = values_source, valuation_evidence_ref = 'sha256:' || app.auth_json_hash(values_source),
        reservation_operation_id = operation
    WHERE id = c.id;
    IF stakes_count = 0 THEN
      UPDATE app.ai_loss_exposure SET state = 'released', loss_coins = 0 WHERE commitment_id = c.id AND state = 'reserved';
    END IF;
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  EXCEPTION WHEN SQLSTATE 'SW002' THEN rejected := true;
  END;
  IF rejected THEN RETURN app.finish_account_command(receipt.id, false, failure); END IF;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', c.id, 'state', CASE WHEN stakes_count = 0 THEN 'canceled' ELSE 'committed' END, 'termsRevision', c.terms_revision::text));
END $function$
;

CREATE OR REPLACE FUNCTION app.buy_listing(p_actor uuid, p_listing uuid, p_revision text, p_price text, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  listing app.market_listing;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  give jsonb;
  want jsonb;
  v_assessment jsonb;
  seller_restricted boolean;
  buyer_restricted boolean;
  unit_price numeric;
  v_fee_coins numeric;
  seller_net numeric;
  restriction_error text;
  operation uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  seller_coin_inv uuid;
  buyer_coin_inv uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy', p_listing::text, jsonb_build_object('revision', p_revision, 'price', p_price));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  SELECT * INTO listing FROM app.market_listing WHERE id = p_listing;
  IF NOT FOUND OR listing.seller_id = p_actor OR p_revision IS NULL OR p_price IS NULL
  OR p_revision !~ '^[1-9][0-9]{0,77}$' OR p_price !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing unavailable'));
  END IF;
  IF NOT app.lock_contact_pair(p_actor, listing.seller_id, true) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'market accounts unavailable'));
  END IF;
  SELECT * INTO STRICT listing FROM app.market_listing WHERE id = p_listing FOR NO KEY UPDATE;
  IF listing.state <> 'listed' OR listing.remaining_quantity <> listing.quantity OR listing.revision::text <> p_revision OR listing.total_price_coins::text <> p_price THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing terms or state changed'));
  END IF;
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key = 'coin' AND kind = 'coin';
  give := jsonb_build_array(jsonb_build_object('assetId', listing.asset_definition_id, 'quantity', listing.quantity::text));
  want := jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', listing.total_price_coins::text));
  v_assessment := app.assess_exchange(give, want);
  seller_restricted := app.account_trade_restricted(listing.seller_id);
  buyer_restricted := app.account_trade_restricted(p_actor);
  unit_price := div(listing.total_price_coins + listing.quantity - 1, listing.quantity);
  restriction_error := app.check_restricted_market_buy(p_actor, listing.asset_definition_id, unit_price, listing.total_price_coins, true);
  IF restriction_error IS NOT NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
  END IF;
  v_fee_coins := app.marketplace_fee_coins(unit_price, listing.total_price_coins);
  seller_net := listing.total_price_coins - v_fee_coins;

  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = listing.seller_id AND state = 'active';
  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[listing.asset_definition_id, coin]);
  IF NOT app.bundle_available(seller_owner, give, listing.hold_id) OR NOT app.bundle_available(buyer_owner, want) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'market assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_purchase', p_listing::text, 'market_purchase', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  UPDATE app.asset_hold SET state = 'consumed' WHERE id = listing.hold_id;

  SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
  SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (operation, seller_asset_inv, 'debit', listing.quantity, 'exchange', p_listing::text),
    (operation, buyer_coin_inv, 'debit', listing.total_price_coins, 'exchange', p_listing::text),
    (operation, buyer_asset_inv, 'credit', listing.quantity, 'exchange', p_listing::text);
  IF seller_net > 0 THEN
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, seller_coin_inv, 'credit', seller_net, 'exchange', p_listing::text);
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.market_listing
  SET state = 'sold',
      remaining_quantity = 0,
      buyer_id = p_actor,
      settlement_operation_id = operation,
      paid_coins = total_price_coins,
      fee_coins = v_fee_coins,
      completed_at = clock_timestamp(),
      assessment = v_assessment || jsonb_build_object('senderRestricted', seller_restricted, 'recipientRestricted', buyer_restricted, 'feeCoins', v_fee_coins::text)
  WHERE id = p_listing;

  INSERT INTO app.market_fill(
    listing_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
    order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
  ) VALUES (
    p_listing, listing.seller_id, p_actor, listing.asset_definition_id, listing.quantity, unit_price,
    listing.total_price_coins, v_fee_coins, seller_net, operation, buyer_restricted, seller_restricted
  );

  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (listing.seller_id, 'market_sold', p_listing::text, 'Marketplace listing sold') ON CONFLICT DO NOTHING;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_listing));
END $function$
;

CREATE OR REPLACE FUNCTION app.buy_listing_partial(p_actor uuid, p_listing uuid, p_quantity text, p_revision text, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  listing app.market_listing;
  qty numeric;
  unit_price numeric;
  order_total numeric;
  v_fee_coins numeric;
  seller_net numeric;
  next_remaining numeric;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  buyer_coin_inv uuid;
  seller_coin_inv uuid;
  seller_restricted boolean;
  buyer_restricted boolean;
  restriction_error text;
  operation uuid;
  fill_id uuid := gen_random_uuid();
  v_assessment jsonb;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy_partial', p_listing::text, jsonb_build_object('quantity', p_quantity, 'revision', p_revision));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF p_quantity IS NULL OR p_revision IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' OR p_revision !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'invalid partial purchase terms'));
  END IF;
  qty := p_quantity::numeric;
  SELECT * INTO listing FROM app.market_listing WHERE id = p_listing;
  IF NOT FOUND OR listing.seller_id = p_actor THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing unavailable'));
  END IF;
  IF NOT app.lock_contact_pair(p_actor, listing.seller_id, true) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'market accounts unavailable'));
  END IF;
  SELECT * INTO STRICT listing FROM app.market_listing WHERE id = p_listing FOR NO KEY UPDATE;
  IF listing.state <> 'listed' OR listing.revision::text <> p_revision OR qty > listing.remaining_quantity THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing quantity or revision changed'));
  END IF;
  IF mod(listing.total_price_coins, listing.quantity) <> 0 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing price is not evenly divisible for partial fills'));
  END IF;
  unit_price := div(listing.total_price_coins, listing.quantity);
  order_total := unit_price * qty;
  v_fee_coins := app.marketplace_fee_coins(unit_price, order_total);
  seller_net := order_total - v_fee_coins;

  seller_restricted := app.account_trade_restricted(listing.seller_id);
  buyer_restricted := app.account_trade_restricted(p_actor);
  restriction_error := app.check_restricted_market_buy(p_actor, listing.asset_definition_id, unit_price, order_total, true);
  IF restriction_error IS NOT NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
  END IF;

  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = listing.seller_id AND state = 'active';
  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[listing.asset_definition_id, coin]);
  IF NOT app.bundle_available(seller_owner, jsonb_build_array(jsonb_build_object('assetId', listing.asset_definition_id, 'quantity', qty::text)), listing.hold_id)
  OR NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', order_total::text))) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'market assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_purchase', fill_id::text, 'market_fill', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;

  next_remaining := listing.remaining_quantity - qty;
  IF next_remaining = 0 THEN
    UPDATE app.asset_hold SET state = 'consumed' WHERE id = listing.hold_id;
  ELSE
    UPDATE app.hold_line SET quantity = next_remaining WHERE hold_id = listing.hold_id;
  END IF;

  SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
  SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (operation, seller_asset_inv, 'debit', qty, 'exchange', fill_id::text),
    (operation, buyer_coin_inv, 'debit', order_total, 'exchange', fill_id::text),
    (operation, buyer_asset_inv, 'credit', qty, 'exchange', fill_id::text);
  IF seller_net > 0 THEN
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, seller_coin_inv, 'credit', seller_net, 'exchange', fill_id::text);
  END IF;

  IF next_remaining = 0 THEN
    v_assessment := app.assess_exchange(
      jsonb_build_array(jsonb_build_object('assetId', listing.asset_definition_id, 'quantity', listing.quantity::text)),
      jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', listing.total_price_coins::text))
    );
    UPDATE app.market_listing
    SET state = 'sold',
        remaining_quantity = 0,
        buyer_id = p_actor,
        settlement_operation_id = operation,
        paid_coins = total_price_coins,
        fee_coins = listing.fee_coins + v_fee_coins,
        completed_at = clock_timestamp(),
        revision = revision + 1,
        assessment = v_assessment || jsonb_build_object('senderRestricted', seller_restricted, 'recipientRestricted', buyer_restricted, 'partialFillFinal', true)
    WHERE id = listing.id;
  ELSE
    UPDATE app.market_listing
    SET remaining_quantity = next_remaining,
        fee_coins = listing.fee_coins + v_fee_coins,
        revision = revision + 1
    WHERE id = listing.id;
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  INSERT INTO app.market_fill(
    id, listing_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
    order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
  ) VALUES (
    fill_id, listing.id, listing.seller_id, p_actor, listing.asset_definition_id, qty, unit_price,
    order_total, v_fee_coins, seller_net, operation, buyer_restricted, seller_restricted
  );
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', fill_id, 'remainingQuantity', next_remaining::text, 'feeCoins', v_fee_coins::text));
END $function$
;

CREATE OR REPLACE FUNCTION app.create_event_lobby(p_params jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_play_mode text;
  v_visibility text;
  v_title text;
  v_card_source text;
  v_structure text;
  v_profile_id uuid;
  v_profile app.table_profile_revision;
  v_format_id uuid;
  v_commander_bracket smallint;
  v_cube_rev_id uuid;
  v_cube_mode text;
  v_cube_cards integer;
  v_cube_custom boolean;
  v_cube_sealed timestamptz;
  v_limited_ownership text;
  v_pack_funding_mode text;
  v_req_prod_id uuid;
  v_req_prod_qty smallint;
  v_target_seats smallint;
  v_total_rounds smallint;
  v_allow_ai boolean;
  v_allow_custom boolean;
  v_share_decks boolean;
  v_planechase boolean;
  v_roi smallint;
  v_is_2hg boolean;
  v_host_is_spectator boolean;
  v_host_team_ref text;
  v_host_deck_rev_id uuid;
  v_host_owned_packs smallint := 0;
  v_entry_pool_id uuid;
  v_entry_unit_coins numeric(78,0);
  v_prize_fee_coins numeric(78,0);
  v_host_extra_fee numeric(78,0);
  v_spectator_delay integer;
  v_org_zero_delay boolean;
  v_is_restricted boolean;
  v_event_id uuid;
  v_invite_code text := NULL;
  v_expires_at timestamptz := clock_timestamp() + interval '30 minutes';
  v_prize_slots jsonb;
  v_slot jsonb;
  v_slot_rank smallint;
  v_slot_kind text;
  v_slot_asset_def uuid;
  v_slot_sealed_id uuid;
  v_slot_pool_id uuid;
  v_slot_qty integer;
  v_slot_res jsonb;
  v_slot_res_id uuid;
  v_slot_quote numeric(78,0);
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  v_all_pool_ids uuid[] := ARRAY[]::uuid[];
  v_all_inv_ids uuid[] := ARRAY[]::uuid[];
  v_host_owner_id uuid;
  v_coin_def uuid;
  v_coin_inv uuid;
  v_pack_def uuid;
  v_pack_inv uuid;
  v_inv_id uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_host_part_id uuid;
  v_host_entry_hold_id uuid;
  v_host_funding_hold_id uuid;
  v_host_seat_owned smallint := 0;
  v_host_seat_missing smallint := 0;
  v_host_seat_entry_coins numeric(78,0) := 0;
  v_host_seat_total_coins numeric(78,0) := 0;
  v_funded_total_req integer := 0;
  v_funded_owned integer := 0;
  v_funded_missing integer := 0;
  v_funded_coins numeric(78,0) := 0;
  v_rem integer;
  v_chunk integer;
  v_res jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_params IS NULL OR jsonb_typeof(p_params) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'event payload must be an object'));
  END IF;

  -- Serialize per-account active-event check cleanly.
  PERFORM pg_advisory_xact_lock(hashtextextended('active_event_account:' || actor::text, 0));
  IF app.account_has_active_sync_event(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event'));
  END IF;

  BEGIN
    v_play_mode := coalesce(p_params->>'playMode', 'open');
    v_visibility := coalesce(p_params->>'visibility', 'open');
    v_title := btrim(coalesce(p_params->>'title', ''));
    v_card_source := coalesce(p_params->>'cardSource', 'constructed');
    v_structure := coalesce(p_params->>'tournamentStructure', 'single_match');
    v_profile_id := (p_params->>'tableProfileRevisionId')::uuid;
    v_format_id := NULLIF(p_params->>'formatId', '')::uuid;
    v_commander_bracket := NULLIF(p_params->>'commanderBracket', '')::smallint;
    v_cube_rev_id := NULLIF(p_params->>'cubeRevisionId', '')::uuid;
    v_limited_ownership := coalesce(
      p_params->>'limitedOwnership',
      CASE WHEN v_play_mode = 'open' THEN 'open_free' ELSE 'keeper' END
    );
    v_pack_funding_mode := coalesce(p_params->>'packFundingMode', 'none');
    v_req_prod_id := NULLIF(p_params->>'requiredSealedProductId', '')::uuid;
    v_req_prod_qty := coalesce((p_params->>'requiredProductQty')::smallint, 0);
    v_target_seats := coalesce((p_params->>'targetSeats')::smallint, 2);
    v_total_rounds := coalesce((p_params->>'totalRounds')::smallint, 1);
    v_allow_ai := coalesce((p_params->>'allowAiBots')::boolean, false);
    v_allow_custom := coalesce((p_params->>'allowCustomCards')::boolean, false);
    v_share_decks := coalesce((p_params->>'shareHostDecks')::boolean, false);
    v_planechase := coalesce((p_params->>'planechaseEnabled')::boolean, false);
    v_roi := NULLIF(p_params->>'rangeOfInfluence', '')::smallint;
    v_host_is_spectator := coalesce((p_params->>'hostIsSpectator')::boolean, false);
    v_host_team_ref := NULLIF(btrim(coalesce(p_params->>'hostTeamRef', '')), '');
    v_host_deck_rev_id := NULLIF(p_params->>'hostDeckRevisionId', '')::uuid;
    v_host_owned_packs := greatest(0, coalesce((p_params->>'hostOwnedPacksToUse')::smallint, 0));
    v_entry_pool_id := NULLIF(p_params->>'poolId', '')::uuid;
    v_entry_unit_coins := coalesce((p_params->>'entryProductUnitCoins')::numeric(78,0), 0);
    v_prize_fee_coins := coalesce((p_params->>'prizeFeePerPlayerCoins')::numeric(78,0), 0);
    v_host_extra_fee := coalesce((p_params->>'hostExtraFeeCoins')::numeric(78,0), 0);
    v_spectator_delay := coalesce((p_params->>'spectatorDelaySeconds')::integer, 240);
    v_org_zero_delay := coalesce((p_params->>'organizerZeroDelay')::boolean, false);
    v_prize_slots := coalesce(p_params->'prizeSlots', '[]'::jsonb);
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'invalid event parameter type'));
  END;

  IF v_play_mode NOT IN ('open', 'collection')
     OR v_visibility NOT IN ('open', 'friends_only', 'invite_only')
     OR length(v_title) NOT BETWEEN 1 AND 160
     OR v_card_source NOT IN ('constructed', 'booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed')
     OR v_structure NOT IN ('single_match', 'swiss', 'single_elimination', 'round_robin', 'multiplayer_pods')
     OR v_profile_id IS NULL
     OR v_target_seats NOT BETWEEN 2 AND 128
     OR v_total_rounds NOT BETWEEN 1 AND 16
     OR v_entry_unit_coins < 0 OR v_prize_fee_coins < 0 OR v_host_extra_fee < 0
     OR jsonb_typeof(v_prize_slots) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'invalid event configuration'));
  END IF;

  IF v_play_mode = 'open' AND (v_host_extra_fee > 0 OR v_prize_fee_coins > 0 OR v_entry_unit_coins > 0) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('fees', 'open play events must be free to enter'));
  END IF;

  -- Enforce 6 orthogonal matrix rules from declarative table_profile_revision capabilities.
  SELECT * INTO v_profile FROM app.table_profile_revision WHERE id = v_profile_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'table profile unavailable'));
  END IF;

  -- Rule 1: Hard runtime gate.
  IF NOT v_profile.engine_supported THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'table profile is not supported by the rules engine'));
  END IF;

  -- Rule 2: Structure x Profile.
  IF v_structure = 'single_match' THEN
    IF v_target_seats < v_profile.min_seats_per_match OR v_target_seats > v_profile.max_seats_per_match THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'targetSeats outside profile seat bounds'));
    END IF;
    IF (v_profile.entry_unit = 'team_2' AND (v_target_seats % 2) <> 0)
       OR (v_profile.entry_unit = 'team_3' AND (v_target_seats % 3) <> 0) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'targetSeats must be divisible by team size'));
    END IF;
  ELSIF v_structure IN ('swiss', 'single_elimination', 'round_robin') THEN
    IF NOT v_profile.allows_multi_round OR v_profile.sides_per_match IS DISTINCT FROM 2 OR v_profile.is_asymmetric_roles THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('structure', 'table profile does not support two-sided multi-round tournaments'));
    END IF;
    IF v_profile.entry_unit = 'team_2' AND (v_target_seats % 2) <> 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', '2HG tournament seats must be even'));
    END IF;
  ELSIF v_structure = 'multiplayer_pods' THEN
    IF NOT v_profile.allows_multi_round OR v_profile.entry_unit <> 'solo' OR v_profile.sides_per_match IS NOT NULL OR v_profile.is_asymmetric_roles OR v_target_seats < 4 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('structure', 'multiplayer_pods requires a solo FFA profile with at least 4 seats'));
    END IF;
  END IF;

  v_is_2hg := (v_profile.entry_unit = 'team_2');

  -- Rule 3: Team ref required for team profiles when host is seated.
  IF NOT v_host_is_spectator AND v_profile.entry_unit IN ('team_2', 'team_3') AND v_host_team_ref IS NULL THEN
    v_host_team_ref := 'team_a';
  END IF;

  -- Rule 4 & 5: Modifiers and Card Source gating.
  IF v_planechase AND NOT v_profile.supports_planechase THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('planechase', 'table profile does not support planechase'));
  END IF;
  IF v_roi IS NOT NULL AND (NOT v_profile.supports_roi OR v_target_seats < 4) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rangeOfInfluence', 'range of influence requires a supported 4+ seat profile'));
  END IF;
  IF (v_allow_custom OR v_share_decks) THEN
    IF v_play_mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('customCards', 'custom cards and shared host decks require open play'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  IF v_card_source = 'constructed' AND v_format_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('formatId', 'constructed events require a formatId'));
  END IF;

  IF v_card_source IN ('cube_draft', 'cube_sealed') THEN
    IF v_cube_rev_id IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cubeRevisionId', 'cube events require a sealed cubeRevisionId'));
    END IF;
    SELECT c.mode, r.card_count, r.has_custom_cards, r.sealed_at
    INTO v_cube_mode, v_cube_cards, v_cube_custom, v_cube_sealed
    FROM app.cube_revision r
    JOIN app.cube c ON c.id = r.cube_id
    WHERE r.id = v_cube_rev_id AND c.account_id = actor AND c.archived_at IS NULL;
    IF v_cube_mode IS NULL OR v_cube_sealed IS NULL OR v_cube_mode <> v_play_mode OR v_cube_cards < 180 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cubeRevisionId', 'cube revision must be owned, sealed, mode-matched, and at least 180 cards'));
    END IF;
    IF v_cube_custom AND NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  -- Enforce trade_restricted host rule: host_extra_fee_coins = 0.
  v_is_restricted := app.account_trade_restricted(actor);
  IF v_is_restricted AND v_host_extra_fee > 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('tradeRestricted', 'trade_restricted hosts cannot charge an extra coin fee'));
  END IF;

  FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
    v_slot_kind := v_slot->>'sourceKind';
    IF v_slot_kind = 'system_coin_pool' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'player-hosted events cannot pay coin prizes'));
    END IF;
    IF v_slot_kind NOT IN ('host_asset', 'supply_purchase') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'invalid prize slot sourceKind'));
    END IF;
    IF v_play_mode = 'open' AND v_slot_kind = 'supply_purchase' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'open play events only support host_asset prizes'));
    END IF;
    IF v_slot_kind = 'supply_purchase' THEN
      v_slot_pool_id := NULLIF(v_slot->>'poolId', '')::uuid;
      v_slot_sealed_id := NULLIF(v_slot->>'sealedProductId', '')::uuid;
      IF v_slot_pool_id IS NULL OR v_slot_sealed_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'supply_purchase prize slots require poolId and sealedProductId'));
      END IF;
      v_all_pool_ids := array_append(v_all_pool_ids, v_slot_pool_id);
    END IF;
  END LOOP;

  -- Resolve entry supply pool if host_funded or seated player_funded needs Supply packs.
  IF v_play_mode = 'collection' AND v_req_prod_qty > 0 AND v_req_prod_id IS NOT NULL THEN
    IF v_pack_funding_mode = 'host_funded' THEN
      v_funded_total_req := v_target_seats::integer * v_req_prod_qty::integer;
      v_funded_owned := least(v_funded_total_req, v_host_owned_packs::integer);
      v_funded_missing := v_funded_total_req - v_funded_owned;
    ELSIF v_pack_funding_mode = 'player_funded' AND NOT v_host_is_spectator THEN
      v_host_seat_owned := least(v_req_prod_qty, v_host_owned_packs);
      v_host_seat_missing := v_req_prod_qty - v_host_seat_owned;
    END IF;

    IF v_funded_missing > 0 OR v_host_seat_missing > 0 THEN
      IF v_entry_pool_id IS NULL THEN
        SELECT p.id INTO v_entry_pool_id
        FROM app.set_supply_pool p
        JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
        WHERE sp.id = v_req_prod_id AND p.state = 'active'
        ORDER BY p.created_at DESC
        LIMIT 1;
      END IF;
      IF v_entry_pool_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
      END IF;
      v_all_pool_ids := array_append(v_all_pool_ids, v_entry_pool_id);
    END IF;
  END IF;

  IF v_visibility = 'invite_only' THEN
    v_invite_code := substr(md5(gen_random_uuid()::text || ':' || actor::text), 1, 12);
  END IF;

  INSERT INTO app.event (
    origin, host_account_id, host_is_spectator, play_mode, visibility, title,
    card_source, tournament_structure, table_profile_revision_id,
    format_id, commander_bracket, cube_revision_id,
    limited_ownership, pack_funding_mode, required_sealed_product_id, required_product_qty,
    target_seats, min_seats, total_rounds,
    allow_ai_bots, allow_custom_cards, share_host_decks,
    planechase_enabled, range_of_influence, is_two_headed_giant, is_ranked,
    entry_product_unit_coins, prize_fee_per_player_coins, host_extra_fee_coins,
    spectator_delay_seconds, organizer_zero_delay,
    state, lobby_expires_at, invite_code
  ) VALUES (
    'player', actor, v_host_is_spectator, v_play_mode, v_visibility, v_title,
    v_card_source, v_structure, v_profile_id,
    v_format_id, v_commander_bracket, v_cube_rev_id,
    v_limited_ownership, v_pack_funding_mode, v_req_prod_id, v_req_prod_qty,
    v_target_seats, v_target_seats, v_total_rounds,
    v_allow_ai, v_allow_custom, v_share_decks,
    v_planechase, v_roi, v_is_2hg, false,
    v_entry_unit_coins, v_prize_fee_coins, v_host_extra_fee,
    v_spectator_delay, v_org_zero_delay,
    'lobby', v_expires_at, v_invite_code
  ) RETURNING id INTO v_event_id;

  -- Lock 2: Lock all affected set_supply_pool rows strictly ORDER BY id before any inventory_asset.
  IF cardinality(v_all_pool_ids) > 0 THEN
    PERFORM id FROM app.set_supply_pool
    WHERE id = ANY(v_all_pool_ids)
    ORDER BY id FOR UPDATE;
  END IF;

  -- Ensure all required host inventory_asset rows exist, then lock ALL strictly ORDER BY id (Lock 3).
  SELECT id INTO v_host_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  SELECT id INTO v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';

  IF v_host_owner_id IS NOT NULL THEN
    IF v_coin_def IS NOT NULL AND (
      v_prize_fee_coins > 0 OR v_funded_missing > 0 OR v_host_seat_missing > 0
      OR EXISTS (SELECT 1 FROM jsonb_array_elements(v_prize_slots) el WHERE el->>'sourceKind' = 'supply_purchase')
    ) THEN
      v_coin_inv := app.ensure_inventory(v_host_owner_id, v_coin_def);
      v_all_inv_ids := array_append(v_all_inv_ids, v_coin_inv);
    END IF;

    IF (v_funded_owned > 0 OR v_host_seat_owned > 0) AND v_req_prod_id IS NOT NULL THEN
      v_pack_def := app.ensure_sealed_product_asset(v_req_prod_id);
      v_pack_inv := app.ensure_inventory(v_host_owner_id, v_pack_def);
      v_all_inv_ids := array_append(v_all_inv_ids, v_pack_inv);
    END IF;

    FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
      IF v_slot->>'sourceKind' = 'host_asset' THEN
        v_slot_asset_def := NULLIF(v_slot->>'assetDefinitionId', '')::uuid;
        IF v_slot_asset_def IS NOT NULL THEN
          v_inv_id := app.ensure_inventory(v_host_owner_id, v_slot_asset_def);
          v_all_inv_ids := array_append(v_all_inv_ids, v_inv_id);
        END IF;
      END IF;
    END LOOP;

    IF cardinality(v_all_inv_ids) > 0 THEN
      PERFORM id FROM app.inventory_asset
      WHERE id = ANY(v_all_inv_ids)
      ORDER BY id FOR UPDATE;
    END IF;
  END IF;

  -- Escrow prize slots (`host_asset` and escrow-backed `supply_purchase`).
  IF jsonb_array_length(v_prize_slots) > 0 THEN
    FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
      v_slot_rank := (v_slot->>'targetRank')::smallint;
      v_slot_kind := v_slot->>'sourceKind';
      v_slot_asset_def := NULLIF(v_slot->>'assetDefinitionId', '')::uuid;
      v_slot_sealed_id := NULLIF(v_slot->>'sealedProductId', '')::uuid;
      v_slot_pool_id := NULLIF(v_slot->>'poolId', '')::uuid;
      v_slot_qty := (v_slot->>'quantity')::integer;
      v_hold_id := NULL;
      v_slot_res_id := NULL;

      IF v_slot_rank IS NULL OR v_slot_rank < 1 OR v_slot_rank > v_target_seats
         OR v_slot_qty IS NULL OR v_slot_qty < 1 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid prize slot rank or quantity';
      END IF;

      IF v_slot_kind = 'host_asset' THEN
        IF v_host_owner_id IS NULL OR v_slot_asset_def IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'host_asset prize requires active owner and assetDefinitionId';
        END IF;
        v_inv_id := app.ensure_inventory(v_host_owner_id, v_slot_asset_def);
        IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_slot_asset_def, 'quantity', v_slot_qty::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient host inventory for prize slot';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_prize_hold', v_event_id::text || ':rank:' || v_slot_rank::text || ':' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_prize', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_inv_id, v_slot_qty);

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

      ELSIF v_slot_kind = 'supply_purchase' THEN
        IF v_host_owner_id IS NULL OR v_coin_inv IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'active host coin inventory required for supply_purchase prize';
        END IF;
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_slot_pool_id;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_slot_sealed_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool or sealed product unavailable for prize slot';
        END IF;
        v_slot_quote := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          v_slot_qty,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF v_slot_quote IS NULL OR v_slot_quote <= 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for prize slot';
        END IF;
        IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_slot_quote::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available coins to escrow supply_purchase prize';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_prize_hold', v_event_id::text || ':supply_rank:' || v_slot_rank::text || ':' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_prize', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_coin_inv, v_slot_quote);

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        v_slot_res := app.reserve_set_supply_units(
          v_slot_pool_id, v_slot_sealed_id, v_event_id, actor, 'prize_pack',
          v_slot_qty, v_hold_id, v_expires_at
        );
        IF v_slot_res->>'status' <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_slot_res->'data'->>'stock', v_slot_res->'data'->>'limit', v_slot_res->'data'->>'hold', 'supply prize reservation failed');
        END IF;
        v_slot_res_id := (v_slot_res->'data'->>'reservationId')::uuid;
      END IF;

      INSERT INTO app.event_prize_slot (
        event_id, target_rank, source_kind, asset_definition_id, sealed_product_id,
        quantity, host_hold_id, supply_reservation_id
      ) VALUES (
        v_event_id, v_slot_rank, v_slot_kind, v_slot_asset_def, v_slot_sealed_id,
        v_slot_qty, v_hold_id, v_slot_res_id
      );
    END LOOP;
  END IF;

  -- Escrow host_funded packs upfront for all target_seats (owned packs + Supply reservations).
  IF v_play_mode = 'collection' AND v_pack_funding_mode = 'host_funded' AND v_funded_total_req > 0 THEN
    IF v_host_owner_id IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'active host asset owner required for host_funded packs';
    END IF;
    IF v_funded_missing > 0 THEN
      SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_entry_pool_id;
      SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_prod_id AND active;
      IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool unavailable for host_funded packs';
      END IF;
      v_funded_coins := app.quote_set_pool_sku_coins(
        v_sp.base_price_coins,
        v_sp.pack_equivalent_units,
        v_funded_missing,
        v_pool.starting_pack_units,
        v_pool.remaining_pack_units - v_pool.reserved_pack_units
      );
      IF v_funded_coins IS NULL OR v_funded_coins <= 0 THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for host_funded packs';
      END IF;
      IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_funded_coins::text))) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available coins for host_funded packs';
      END IF;
    END IF;
    IF v_funded_owned > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_funded_owned::text))) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available owned packs for host_funded event';
    END IF;

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry_hold', v_event_id::text || ':host_funded:' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
    RETURNING id INTO v_hold_op;

    INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (v_host_owner_id, 'event_entry', v_event_id::text, 'held', v_hold_op)
    RETURNING id INTO v_host_funding_hold_id;

    IF v_funded_coins > 0 THEN
      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_host_funding_hold_id, v_coin_inv, v_funded_coins);
    END IF;
    IF v_funded_owned > 0 THEN
      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_host_funding_hold_id, v_pack_inv, v_funded_owned);
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;
    UPDATE app.event SET host_funding_hold_id = v_host_funding_hold_id WHERE id = v_event_id;

    v_rem := v_funded_missing;
    WHILE v_rem > 0 LOOP
      v_chunk := least(v_rem, 72);
      v_res := app.reserve_set_supply_units(
        v_entry_pool_id, v_req_prod_id, v_event_id, actor, 'entry_pack',
        v_chunk, v_host_funding_hold_id, v_expires_at
      );
      IF v_res->>'status' <> 'success' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'limit', v_res->'data'->>'hold', 'host_funded supply reservation failed');
      END IF;
      v_rem := v_rem - v_chunk;
    END LOOP;
  END IF;

  -- Seat the host at seat_index 0 unless host chose non-playing spectator mode.
  -- In Collection Play, escrow host's seat 0 entry packs + prize fee (excluding host_extra_fee_coins).
  IF NOT v_host_is_spectator THEN
    IF v_play_mode = 'collection' THEN
      IF v_host_seat_missing > 0 THEN
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_entry_pool_id;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_prod_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool unavailable for host entry packs';
        END IF;
        v_host_seat_entry_coins := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          v_host_seat_missing,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF v_host_seat_entry_coins IS NULL OR v_host_seat_entry_coins <= 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for host entry packs';
        END IF;
      END IF;

      v_host_seat_total_coins := v_host_seat_entry_coins + v_prize_fee_coins;

      IF v_host_seat_total_coins > 0 OR v_host_seat_owned > 0 THEN
        IF v_host_owner_id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'active host asset owner required for seat entry escrow';
        END IF;
        IF v_host_seat_total_coins > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_host_seat_total_coins::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'host does not have enough available coins for seat entry';
        END IF;
        IF v_host_seat_owned > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_host_seat_owned::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'host does not have enough available owned packs for seat entry';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_entry_hold', v_event_id::text || ':host_seat:' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_entry', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_host_entry_hold_id;

        IF v_host_seat_total_coins > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_host_entry_hold_id, v_coin_inv, v_host_seat_total_coins);
        END IF;
        IF v_host_seat_owned > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_host_entry_hold_id, v_pack_inv, v_host_seat_owned);
        END IF;

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        IF v_host_seat_missing > 0 THEN
          v_res := app.reserve_set_supply_units(
            v_entry_pool_id, v_req_prod_id, v_event_id, actor, 'entry_pack',
            v_host_seat_missing, v_host_entry_hold_id, v_expires_at
          );
          IF v_res->>'status' <> 'success' THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'host entry supply reservation failed');
          END IF;
        END IF;
      END IF;
    END IF;

    INSERT INTO app.event_participant (
      event_id, seat_index, team_ref, account_id, controller_kind,
      deck_revision_id, owned_packs_used, entry_hold_id
    ) VALUES (
      v_event_id, 0, v_host_team_ref, actor, 'human',
      v_host_deck_rev_id, v_host_seat_owned, v_host_entry_hold_id
    ) RETURNING id INTO v_host_part_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', v_event_id,
      'hostParticipantId', v_host_part_id,
      'inviteCode', v_invite_code,
      'lobbyExpiresAt', to_char(v_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )
  );
EXCEPTION
  WHEN check_violation OR foreign_key_violation OR invalid_parameter_value THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $function$
;

CREATE OR REPLACE FUNCTION app.create_trade(p_actor uuid, p_recipient uuid, p_give jsonb, p_want jsonb, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  give_assets uuid[];
  want_assets uuid[];
  assets uuid[];
  owner uuid;
  other_owner uuid;
  offer uuid := gen_random_uuid();
  hold uuid;
  operation uuid;
  line jsonb;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'trade_create', p_recipient::text, jsonb_build_object('give', p_give, 'request', p_want));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF NOT app.lock_active_contact_accounts(p_actor, p_recipient) OR NOT app.contact_allowed(p_actor, p_recipient) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('contact', 'trade contact unavailable'));
  END IF;
  BEGIN
    give_assets := app.bundle_asset_ids(p_give);
    want_assets := app.bundle_asset_ids(p_want);
    assets := give_assets || want_assets;
  EXCEPTION WHEN invalid_parameter_value OR invalid_text_representation THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'invalid trade bundle'));
  END;
  IF give_assets && want_assets THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'direct trade bundles cannot contain the same asset on both sides'));
  END IF;
  IF cardinality(assets) = 0 OR EXISTS (SELECT 1 FROM unnest(assets) a WHERE NOT EXISTS (SELECT 1 FROM app.asset_definition d WHERE d.id = a)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'trade assets unavailable'));
  END IF;
  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT other_owner FROM app.asset_owner WHERE account_id = p_recipient AND state = 'active';
  PERFORM app.prepare_exchange_inventory(owner, other_owner, assets);
  IF NOT app.bundle_available(owner, p_give) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available offered assets'));
  END IF;
  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('trade_offer', offer::text, 'trade_offer', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
  VALUES (owner, 'trade', offer::text, 'held', operation) RETURNING id INTO hold;
  INSERT INTO app.trade_offer(id, sender_id, recipient_id, sender_hold_id, terms_revision, state, created_at)
  VALUES (offer, p_actor, p_recipient, hold, 1, 'offered', clock_timestamp());
  INSERT INTO app.trade_line(trade_id, asset_definition_id, side, quantity)
  SELECT offer, (e->>'assetId')::uuid, 'give', (e->>'quantity')::numeric FROM jsonb_array_elements(p_give) e
  UNION ALL SELECT offer, (e->>'assetId')::uuid, 'request', (e->>'quantity')::numeric FROM jsonb_array_elements(p_want) e;
  FOR line IN SELECT value FROM jsonb_array_elements(p_give) LOOP
    INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity)
    SELECT hold, id, (line->>'quantity')::numeric FROM app.inventory_asset
    WHERE owner_id = owner AND asset_definition_id = (line->>'assetId')::uuid;
  END LOOP;
  UPDATE app.trade_offer SET sealed_at = clock_timestamp() WHERE id = offer;
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (p_recipient, 'trade_offer', offer::text, 'Trade offer received') ON CONFLICT DO NOTHING;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', offer));
END $function$
;

CREATE OR REPLACE FUNCTION app.enroll_limited_event(p_actor uuid, p_event uuid, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  ev app.limited_event;
  next_seat smallint;
  enrollment_id uuid := gen_random_uuid();
  owner uuid;
  coin uuid;
  pack_asset uuid;
  coin_inv uuid;
  pack_inv uuid;
  required_bundle jsonb := '[]'::jsonb;
  inv_ids uuid[] := '{}'::uuid[];
  operation uuid;
  hold uuid;
  recent_drops integer := 0;
  latest_drop timestamptz;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'limited_enroll', p_event::text, '{}'::jsonb);
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;

  SELECT * INTO ev FROM app.limited_event WHERE id = p_event FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'registering' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'limited event not open for registration'));
  END IF;
  IF ev.play_mode = 'collection' THEN
    SELECT count(*), max(e.dropped_at)
    INTO recent_drops, latest_drop
    FROM app.limited_enrollment e
    JOIN app.limited_event prior_ev ON prior_ev.id = e.event_id
    WHERE e.account_id = p_actor
      AND e.dropped
      AND e.dropped_at IS NOT NULL
      AND e.dropped_at >= clock_timestamp() - interval '15 minutes'
      AND prior_ev.play_mode = 'collection'
      AND prior_ev.state <> 'canceled';
    IF recent_drops >= 2 AND latest_drop > clock_timestamp() - interval '5 minutes' THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object('cooldown', 'too many recent limited pod withdrawals; wait 5 minutes before joining another collection limited pod')
      );
    END IF;
  END IF;
  IF EXISTS (SELECT 1 FROM app.limited_enrollment WHERE event_id = p_event AND account_id = p_actor AND NOT dropped) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'already enrolled in this event'));
  END IF;

  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.max_seats - 1) gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.limited_enrollment e
    WHERE e.event_id = p_event AND e.seat_index = gs AND NOT e.dropped
  )
  ORDER BY gs
  LIMIT 1;
  IF next_seat IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'limited pod is full'));
  END IF;

  IF ev.entry_coins > 0 OR ev.entry_pack_count > 0 THEN
    SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    IF ev.entry_coins > 0 THEN
      SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
      coin_inv := app.ensure_inventory(owner, coin);
      inv_ids := array_append(inv_ids, coin_inv);
      required_bundle := required_bundle || jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', ev.entry_coins::text));
    END IF;
    IF ev.entry_pack_count > 0 THEN
      SELECT id INTO pack_asset FROM app.asset_definition WHERE kind = 'pack' AND recipe_id = ev.pack_recipe_id;
      IF pack_asset IS NULL THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('packs', 'keeper event pack definition unavailable'));
      END IF;
      pack_inv := app.ensure_inventory(owner, pack_asset);
      inv_ids := array_append(inv_ids, pack_inv);
      required_bundle := required_bundle || jsonb_build_array(jsonb_build_object('assetId', pack_asset, 'quantity', ev.entry_pack_count::text));
    END IF;

    PERFORM id FROM app.inventory_asset WHERE id = ANY(inv_ids) ORDER BY id FOR NO KEY UPDATE;
    IF NOT app.bundle_available(owner, required_bundle) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available coins or owned packs for limited entry'));
    END IF;

    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry', enrollment_id::text, 'limited_enroll', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (owner, 'event_entry', enrollment_id::text, 'held', operation) RETURNING id INTO hold;
    IF ev.entry_coins > 0 THEN
      INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, coin_inv, ev.entry_coins);
    END IF;
    IF ev.entry_pack_count > 0 THEN
      INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, pack_inv, ev.entry_pack_count);
    END IF;
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  END IF;

  INSERT INTO app.limited_enrollment(
    id, event_id, seat_index, account_id, controller_kind, team_index, entry_hold_id, entry_operation_id
  ) VALUES (
    enrollment_id, p_event, next_seat, p_actor, 'human',
    CASE WHEN ev.is_two_headed_giant THEN (next_seat / 2)::smallint ELSE NULL END,
    hold, operation
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', enrollment_id, 'seatIndex', next_seat));
END $function$
;

CREATE OR REPLACE FUNCTION app.fill_buy_order(p_actor uuid, p_order uuid, p_quantity text, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  ord app.market_buy_order;
  qty numeric;
  order_total numeric;
  fee_coins numeric;
  seller_net numeric;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  buyer_coin_inv uuid;
  seller_coin_inv uuid;
  operation uuid;
  fill_id uuid := gen_random_uuid();
  next_remaining numeric;
  buyer_restricted boolean;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy_order_fill', p_order::text, jsonb_build_object('quantity', p_quantity));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF p_quantity IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('quantity', 'invalid fill quantity'));
  END IF;
  qty := p_quantity::numeric;
  SELECT * INTO ord FROM app.market_buy_order WHERE id = p_order;
  IF NOT FOUND OR ord.buyer_id = p_actor THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'buy order unavailable or self-fill blocked'));
  END IF;
  IF NOT app.lock_contact_pair(p_actor, ord.buyer_id, true) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'market accounts unavailable'));
  END IF;
  SELECT * INTO STRICT ord FROM app.market_buy_order WHERE id = p_order FOR NO KEY UPDATE;
  IF ord.state <> 'open' OR qty > ord.remaining_quantity THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'buy order quantity unavailable'));
  END IF;

  order_total := qty * ord.unit_price_coins;
  fee_coins := app.marketplace_fee_coins(ord.unit_price_coins, order_total);
  seller_net := order_total - fee_coins;
  buyer_restricted := app.account_trade_restricted(ord.buyer_id);

  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = ord.buyer_id AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[ord.asset_definition_id, coin]);
  IF NOT app.bundle_available(seller_owner, jsonb_build_array(jsonb_build_object('assetId', ord.asset_definition_id, 'quantity', qty::text)))
  OR NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', order_total::text)), ord.hold_id) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_purchase', fill_id::text, 'market_fill', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;

  -- Consume or reduce the buy order coin hold BEFORE debiting buyer coins so check_available_balance passes.
  next_remaining := ord.remaining_quantity - qty;
  IF next_remaining = 0 THEN
    UPDATE app.asset_hold SET state = 'consumed' WHERE id = ord.hold_id;
  ELSE
    UPDATE app.hold_line SET quantity = next_remaining * ord.unit_price_coins WHERE hold_id = ord.hold_id;
  END IF;

  SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = ord.asset_definition_id;
  SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = ord.asset_definition_id;
  SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
  SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (operation, seller_asset_inv, 'debit', qty, 'exchange', fill_id::text),
    (operation, buyer_coin_inv, 'debit', order_total, 'exchange', fill_id::text),
    (operation, buyer_asset_inv, 'credit', qty, 'exchange', fill_id::text);
  IF seller_net > 0 THEN
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, seller_coin_inv, 'credit', seller_net, 'exchange', fill_id::text);
  END IF;

  IF next_remaining = 0 THEN
    UPDATE app.market_buy_order SET remaining_quantity = 0, state = 'filled', revision = revision + 1, updated_at = clock_timestamp() WHERE id = ord.id;
  ELSE
    UPDATE app.market_buy_order SET remaining_quantity = next_remaining, revision = revision + 1, updated_at = clock_timestamp() WHERE id = ord.id;
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  INSERT INTO app.market_fill(
    id, buy_order_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
    order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
  ) VALUES (
    fill_id, ord.id, p_actor, ord.buyer_id, ord.asset_definition_id, qty, ord.unit_price_coins,
    order_total, fee_coins, seller_net, operation, buyer_restricted, false
  );
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', fill_id, 'remainingQuantity', next_remaining::text, 'feeCoins', fee_coins::text));
END $function$
;

CREATE OR REPLACE FUNCTION app.join_event_lobby(p_event_id uuid, p_team_ref text DEFAULT NULL::text, p_deck_revision_id uuid DEFAULT NULL::uuid, p_owned_packs_to_use smallint DEFAULT 0, p_pool_id uuid DEFAULT NULL::uuid, p_invite_code text DEFAULT NULL::text)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  prof app.table_profile_revision;
  seat_count integer;
  next_seat smallint;
  clean_team text := NULLIF(btrim(coalesce(p_team_ref, '')), '');
  team_cap integer;
  team_count integer;
  owned_packs smallint := greatest(0, coalesce(p_owned_packs_to_use, 0));
  missing_packs integer := 0;
  v_pool_id uuid := p_pool_id;
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  entry_coins numeric(78,0) := 0;
  total_coins numeric(78,0) := 0;
  v_owner_id uuid;
  v_coin_def uuid;
  v_pack_def uuid;
  v_coin_inv uuid;
  v_pack_inv uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_res jsonb;
  v_part_id uuid;
  v_deck_bracket smallint;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event row
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.lobby_expires_at IS NOT NULL AND ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby expired'));
  END IF;

  -- Enforce event visibility access control.
  IF ev.visibility = 'friends_only' AND ev.host_account_id IS NOT NULL AND actor <> ev.host_account_id THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.friendship f
      WHERE f.account_low_id = least(actor, ev.host_account_id)
        AND f.account_high_id = greatest(actor, ev.host_account_id)
        AND f.state = 'accepted'
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'event is restricted to friends of the host'));
    END IF;
  ELSIF ev.visibility = 'invite_only' AND ev.host_account_id IS NOT NULL AND actor <> ev.host_account_id THEN
    IF ev.invite_code IS NULL OR p_invite_code IS NULL OR btrim(p_invite_code) <> ev.invite_code THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'valid invite code is required to join this event'));
    END IF;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('active_event_account:' || actor::text, 0));
  IF app.account_has_active_sync_event(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event'));
  END IF;

  -- Scheduled Collection Play eligibility: maturity, format-matching Collection deck, Commander Bracket.
  IF ev.origin = 'system_scheduled' AND ev.play_mode = 'collection' THEN
    IF ev.card_source = 'constructed' THEN
      IF p_deck_revision_id IS NULL OR NOT EXISTS (
        SELECT 1
        FROM app.deck_revision r
        JOIN app.deck d ON d.id = r.deck_id
        WHERE r.id = p_deck_revision_id
          AND d.account_id = actor
          AND d.mode = 'collection'
          AND d.format_id = ev.format_id
      ) THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('deck', 'valid owned collection deck matching the event format is required')
        );
      END IF;

      IF ev.commander_bracket IS NOT NULL THEN
        SELECT a.assessed_bracket INTO v_deck_bracket
        FROM app.deck_bracket_assessment a
        WHERE a.deck_revision_id = p_deck_revision_id
          AND a.owner_account_id = actor;

        IF v_deck_bracket IS NULL OR v_deck_bracket <> ev.commander_bracket THEN
          RETURN jsonb_build_object(
            'status', 'fail',
            'data', jsonb_build_object(
              'bracket',
              format('deck must be assessed in Commander Bracket %s to enter this event', ev.commander_bracket)
            )
          );
        END IF;
      END IF;
    END IF;
  END IF;

  SELECT * INTO STRICT prof FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id;
  IF seat_count >= ev.target_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'event lobby is full'));
  END IF;

  IF prof.entry_unit IN ('team_2', 'team_3') THEN
    team_cap := CASE WHEN prof.entry_unit = 'team_2' THEN 2 ELSE 3 END;
    IF clean_team IS NULL AND ev.origin = 'system_scheduled' THEN
      SELECT 'team-' || gs::text INTO clean_team
      FROM generate_series(1, greatest(1, ceil(ev.target_seats::numeric / team_cap)::integer)) AS gs
      WHERE (
        SELECT count(*)::integer
        FROM app.event_participant ep
        WHERE ep.event_id = p_event_id AND ep.team_ref = 'team-' || gs::text
      ) < team_cap
      ORDER BY gs ASC
      LIMIT 1;
    END IF;
    IF clean_team IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'teamRef is required for team events'));
    END IF;
    SELECT count(*)::integer INTO team_count
    FROM app.event_participant
    WHERE event_id = p_event_id AND team_ref = clean_team;
    IF team_count >= team_cap THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'selected team is full'));
    END IF;
  END IF;

  -- Pick lowest unused seat_index in [0, target_seats - 1].
  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.target_seats - 1) AS gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND ep.seat_index = gs
  )
  ORDER BY gs ASC
  LIMIT 1;

  -- Compute entry packs + system entry fee + prize fee + host extra fee for Collection Play.
  IF ev.play_mode = 'collection' THEN
    IF ev.pack_funding_mode = 'player_funded' AND ev.required_product_qty > 0 AND ev.required_sealed_product_id IS NOT NULL THEN
      IF owned_packs > ev.required_product_qty THEN
        owned_packs := ev.required_product_qty;
      END IF;
      missing_packs := ev.required_product_qty - owned_packs;
    ELSE
      owned_packs := 0;
      missing_packs := 0;
    END IF;

    IF missing_packs > 0 THEN
      IF v_pool_id IS NULL THEN
        SELECT p.id INTO v_pool_id
        FROM app.set_supply_pool p
        JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
        WHERE sp.id = ev.required_sealed_product_id AND p.state = 'active'
        ORDER BY p.created_at DESC
        LIMIT 1;
      END IF;
      IF v_pool_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
      END IF;

      -- Lock 2: Supply pool before inventory_asset
      SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;
      SELECT * INTO v_sp FROM app.sealed_product WHERE id = ev.required_sealed_product_id AND active;
      IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'supply pool or sealed product unavailable'));
      END IF;

      entry_coins := app.quote_set_pool_sku_coins(
        v_sp.base_price_coins,
        v_sp.pack_equivalent_units,
        missing_packs,
        v_pool.starting_pack_units,
        v_pool.remaining_pack_units - v_pool.reserved_pack_units
      );
      IF entry_coins IS NULL OR entry_coins <= 0 THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock for entry packs'));
      END IF;
    END IF;

    total_coins := entry_coins + ev.system_entry_coins + ev.prize_fee_per_player_coins + ev.host_extra_fee_coins;

    IF total_coins > 0 OR owned_packs > 0 THEN
      SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
      IF v_owner_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'active asset owner unavailable'));
      END IF;

      IF total_coins > 0 THEN
        SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
        v_coin_inv := app.ensure_inventory(v_owner_id, v_coin_def);
      END IF;
      IF owned_packs > 0 THEN
        v_pack_def := app.ensure_sealed_product_asset(ev.required_sealed_product_id);
        v_pack_inv := app.ensure_inventory(v_owner_id, v_pack_def);
      END IF;

      -- Lock 3: Inventory rows strictly ordered by id
      PERFORM id FROM app.inventory_asset
      WHERE id IN (v_coin_inv, v_pack_inv)
      ORDER BY id FOR UPDATE;

      IF total_coins > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', total_coins::text))) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('coins', 'not enough available coins'));
      END IF;
      IF owned_packs > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', owned_packs::text))) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('packs', 'not enough available owned packs'));
      END IF;

      INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
      VALUES ('event_entry_hold', p_event_id::text || ':' || actor::text || ':' || gen_random_uuid()::text, 'unified_event_join_v1', actor, clock_timestamp(), 'pending')
      RETURNING id INTO v_hold_op;

      INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
      VALUES (v_owner_id, 'event_entry', p_event_id::text || ':' || v_hold_op::text, 'held', v_hold_op)
      RETURNING id INTO v_hold_id;

      IF total_coins > 0 THEN
        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_coin_inv, total_coins);
      END IF;
      IF owned_packs > 0 THEN
        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_pack_inv, owned_packs);
      END IF;

      UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

      IF missing_packs > 0 THEN
        v_res := app.reserve_set_supply_units(
          v_pool_id,
          ev.required_sealed_product_id,
          p_event_id,
          actor,
          'entry_pack',
          missing_packs,
          v_hold_id,
          coalesce(ev.lobby_expires_at, clock_timestamp() + interval '30 minutes')
        );
        IF v_res->>'status' <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'supply reservation failed');
        END IF;
      END IF;
    END IF;
  END IF;

  INSERT INTO app.event_participant (
    event_id, seat_index, team_ref, account_id, controller_kind,
    deck_revision_id, owned_packs_used, entry_hold_id
  ) VALUES (
    p_event_id, next_seat, clean_team, actor, 'human',
    p_deck_revision_id, owned_packs, v_hold_id
  ) RETURNING id INTO v_part_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'participantId', v_part_id,
      'seatIndex', next_seat,
      'breakdown', jsonb_build_object(
        'ownedPacksUsed', owned_packs,
        'missingPacks', missing_packs,
        'entryCoins', entry_coins::text,
        'systemEntryCoins', ev.system_entry_coins::text,
        'prizeFeeCoins', ev.prize_fee_per_player_coins::text,
        'hostExtraFeeCoins', ev.host_extra_fee_coins::text,
        'totalCoins', total_coins::text
      )
    )
  );
EXCEPTION
  WHEN unique_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event or seat conflict'));
  WHEN check_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $function$
;

CREATE OR REPLACE FUNCTION app.publish_prediction(p_actor uuid, p_printing uuid, p_target text, p_condition text, p_close timestamp with time zone, p_start timestamp with time zone, p_deadline timestamp with time zone, p_probe uuid, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET "DateStyle" TO 'ISO, YMD'
 SET "TimeZone" TO 'UTC'
AS $function$
DECLARE
  receipt app.command_receipt;
  evidence jsonb;
  market app.prediction_market;
  slots integer;
  terminal date;
  result uuid := gen_random_uuid();
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'prediction_publish', p_printing::text, jsonb_build_object(
    'target', p_target, 'condition', p_condition, 'tradingClosesAt', p_close, 'observationStartsAt', p_start, 'deadline', p_deadline, 'probeId', p_probe
  ));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor FOR NO KEY UPDATE;
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_actor AND state = 'active') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF NOT app.price_decimal_valid(p_target) OR p_target::numeric <= 0 OR p_condition IS NULL OR p_condition NOT IN ('reached_by', 'at_deadline')
  OR p_close IS NULL OR p_start IS NULL OR p_deadline IS NULL OR NOT isfinite(p_close) OR NOT isfinite(p_start) OR NOT isfinite(p_deadline)
  OR p_close <= clock_timestamp() OR p_close > p_start - interval '24 hours' OR p_start > p_deadline OR p_deadline > p_start + interval '366 days' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('terms', 'invalid future sampled-price terms; trading must close at least 24 hours before observation starts'));
  END IF;
  evidence := app.prediction_publication_price(p_printing, p_probe);
  IF evidence->>'status' <> 'success' THEN RETURN app.finish_account_command(receipt.id, false, evidence->'data'); END IF;
  market.observation_starts_at := p_start;
  market.deadline := p_deadline;
  SELECT count(*), max(s.slot) INTO slots, terminal FROM app.prediction_slots(market) s;
  IF slots = 0 OR slots > 366 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('terms', 'at least one complete daily acceptance window required'));
  END IF;
  INSERT INTO app.prediction_market(
    id, creator_id, printing_id, price_metric_ref, target_usd_decimal, condition, deadline, trading_closes_at,
    observation_starts_at, sampling_policy_ref, terminal_slot_ref, rules_revision, payout_coins, next_order_sequence, state, publication_probe_id
  ) VALUES (
    result, p_actor, p_printing, evidence->'data'->>'priceMetric', p_target, p_condition, p_deadline, p_close, p_start,
    'scryfall-daily-12-13-utc-v1', terminal::text, 'scryfall-sampled-gte-v1', 100, 1, 'open', p_probe
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', result));
END $function$
;

CREATE OR REPLACE FUNCTION app.register_swiss_tournament(p_actor uuid, p_tournament uuid, p_deck_revision uuid, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  t app.swiss_tournament;
  reg_id uuid := gen_random_uuid();
  reg_count integer;
  deck_bracket smallint;
  owner uuid;
  coin uuid;
  coin_inv uuid;
  operation uuid;
  hold uuid;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'swiss_register',
    p_tournament::text,
    jsonb_build_object('deckRevisionId', p_deck_revision)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO t FROM app.swiss_tournament WHERE id = p_tournament FOR UPDATE;
  IF NOT FOUND OR t.state <> 'registering' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'tournament registration is closed'));
  END IF;
  IF p_deck_revision IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.deck_revision r JOIN app.deck d ON d.id = r.deck_id
    WHERE r.id = p_deck_revision AND d.account_id = p_actor AND d.format_id = t.format_id
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'valid owned deck matching the tournament format is required'));
  END IF;

  IF t.commander_bracket IS NOT NULL THEN
    SELECT a.assessed_bracket INTO deck_bracket
    FROM app.deck_bracket_assessment a
    WHERE a.deck_revision_id = p_deck_revision
      AND a.owner_account_id = p_actor;

    IF deck_bracket IS NULL OR deck_bracket <> t.commander_bracket THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object(
          'bracket',
          format('deck must be assessed in Commander Bracket %s to enter this event', t.commander_bracket)
        )
      );
    END IF;
  END IF;

  IF EXISTS (SELECT 1 FROM app.swiss_registration WHERE tournament_id = p_tournament AND account_id = p_actor AND NOT dropped) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('registration', 'already registered in this tournament'));
  END IF;
  SELECT count(*) INTO reg_count FROM app.swiss_registration WHERE tournament_id = p_tournament AND NOT dropped;
  IF reg_count >= t.max_players THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'tournament is full'));
  END IF;

  IF t.entry_coins > 0 THEN
    SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    coin_inv := app.ensure_inventory(owner, coin);
    PERFORM id FROM app.inventory_asset WHERE id = coin_inv FOR NO KEY UPDATE;
    IF NOT app.bundle_available(owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', t.entry_coins::text))) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins for swiss entry'));
    END IF;
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry', reg_id::text, 'swiss_register', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (owner, 'event_entry', reg_id::text, 'held', operation) RETURNING id INTO hold;
    INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, coin_inv, t.entry_coins);
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  END IF;

  INSERT INTO app.swiss_registration(
    id, tournament_id, account_id, deck_revision_id, entry_hold_id, entry_operation_id
  ) VALUES (
    reg_id, p_tournament, p_actor, p_deck_revision, hold, operation
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', reg_id));
END $function$
;

CREATE OR REPLACE FUNCTION app.respond_trade(p_actor uuid, p_trade uuid, p_action text, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  offer app.trade_offer;
  peer uuid;
  left_owner uuid;
  right_owner uuid;
  give jsonb;
  want jsonb;
  give_assets uuid[];
  want_assets uuid[];
  v_assessment jsonb;
  sender_restricted boolean;
  recipient_restricted boolean;
  operation uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'trade_response', p_trade::text, jsonb_build_object('action', p_action));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  SELECT * INTO offer FROM app.trade_offer WHERE id = p_trade AND p_actor IN (sender_id, recipient_id);
  IF NOT FOUND OR p_action IS NULL OR p_action NOT IN ('accept', 'reject', 'cancel')
  OR (p_action = 'cancel' AND offer.sender_id <> p_actor) OR (p_action IN ('accept', 'reject') AND offer.recipient_id <> p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('trade', 'trade action unavailable'));
  END IF;
  peer := CASE WHEN offer.sender_id = p_actor THEN offer.recipient_id ELSE offer.sender_id END;
  IF NOT app.lock_contact_pair(p_actor, peer, p_action = 'accept', p_action <> 'accept') OR (p_action = 'accept' AND app.contact_blocked(p_actor, peer)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('contact', 'trade contact unavailable'));
  END IF;
  SELECT * INTO STRICT offer FROM app.trade_offer WHERE id = p_trade FOR NO KEY UPDATE;
  IF offer.state <> 'offered' OR offer.sealed_at IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('trade', 'trade is already terminal'));
  END IF;
  IF p_action <> 'accept' THEN
    UPDATE app.asset_hold SET state = 'released' WHERE id = offer.sender_hold_id;
    UPDATE app.trade_offer SET state = CASE WHEN p_action = 'cancel' THEN 'canceled' ELSE 'rejected' END WHERE id = p_trade;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_trade));
  END IF;

  sender_restricted := app.account_trade_restricted(offer.sender_id);
  recipient_restricted := app.account_trade_restricted(offer.recipient_id);

  SELECT coalesce(jsonb_agg(jsonb_build_object('assetId', asset_definition_id, 'quantity', quantity::text) ORDER BY asset_definition_id), '[]')
  INTO give FROM app.trade_line WHERE trade_id = p_trade AND side = 'give';
  SELECT coalesce(jsonb_agg(jsonb_build_object('assetId', asset_definition_id, 'quantity', quantity::text) ORDER BY asset_definition_id), '[]')
  INTO want FROM app.trade_line WHERE trade_id = p_trade AND side = 'request';
  give_assets := app.bundle_asset_ids(give);
  want_assets := app.bundle_asset_ids(want);
  IF give_assets && want_assets THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'direct trade bundles cannot contain the same asset on both sides'));
  END IF;

  v_assessment := app.assess_exchange(give, want);
  IF (sender_restricted AND NOT COALESCE((v_assessment->>'outgoingAllowed')::boolean, false))
     OR (recipient_restricted AND NOT COALESCE((v_assessment->>'incomingAllowed')::boolean, false)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('value', 'uneven_trade'));
  END IF;
  SELECT id INTO STRICT left_owner FROM app.asset_owner WHERE account_id = offer.sender_id AND state = 'active';
  SELECT id INTO STRICT right_owner FROM app.asset_owner WHERE account_id = offer.recipient_id AND state = 'active';
  PERFORM app.prepare_exchange_inventory(left_owner, right_owner, give_assets || want_assets);
  IF NOT app.bundle_available(left_owner, give, offer.sender_hold_id) OR NOT app.bundle_available(right_owner, want) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'trade assets no longer available'));
  END IF;
  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('trade_settlement', p_trade::text, 'trade_settlement', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  UPDATE app.asset_hold SET state = 'consumed' WHERE id = offer.sender_hold_id;
  PERFORM app.apply_exchange(left_owner, right_owner, give, want, operation, p_trade::text);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.trade_offer
  SET state = 'accepted',
      settlement_operation_id = operation,
      assessment = v_assessment || jsonb_build_object('senderRestricted', sender_restricted, 'recipientRestricted', recipient_restricted)
  WHERE id = p_trade;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (offer.sender_id, 'trade_accepted', p_trade::text, 'Trade accepted') ON CONFLICT DO NOTHING;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_trade));
END $function$
;



COMMIT;
