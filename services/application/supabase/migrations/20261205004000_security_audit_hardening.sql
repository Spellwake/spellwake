-- Security audit hardening & unified Collection Play progression:
-- 1. Unordered pair counting in app.check_restricted_market_sell.
-- 2. Remove partial-fill fee evasion cliff in app.marketplace_fee_coins (ceiling 3% for unit_price >= 25).
-- 3. Enforce restricted-seller fair-market band & daily cap inside app.create_listing auto-cross,
--    and fix AB-BA deadlock lock ordering in app.create_listing and app.place_buy_order.
-- 4. Enforce DM-only, active-account, block-list, body-length, and attachment-size checks in app.send_dm_attachment.
-- 5. Enforce deck_revision_id ownership (respecting share_host_decks) & play_mode on app.event_participant,
--    plus active-account write-freeze triggers on app.event_participant, app.cube, and app.trade_session.
-- 6. Unify Daily Quests, League Milestones, and Welcome Milestones to count any Collection Play game
--    (matchmade, friend rooms, or AI bot games).
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Unordered pair counting in app.check_restricted_market_sell
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.check_restricted_market_sell(
  p_seller uuid,
  p_asset uuid,
  p_unit_price numeric,
  p_order_total numeric
) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  utc_day_start timestamptz := date_trunc('day', clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC';
  active_listings bigint := 0;
  sold_today numeric := 0;
  listed_open numeric := 0;
  mature_sales bigint := 0;
  mature_pairs bigint := 0;
  median_price numeric;
  band_low numeric;
  band_high numeric;
  asset_kind text;
  asset_recipe_id uuid;
  rarity_val text;
  pack_quote jsonb;
  pack_unit_price numeric;
  rarity_floor numeric;
BEGIN
  SELECT count(*), coalesce(sum(l.total_price_coins), 0)
  INTO active_listings, listed_open
  FROM app.market_listing l
  WHERE l.seller_id = p_seller
    AND l.state = 'listed'
    AND l.remaining_quantity > 0;

  IF active_listings >= 5 THEN
    RETURN 'new accounts may have at most 5 active listings';
  END IF;

  SELECT coalesce(sum(f.order_total_coins), 0)
  INTO sold_today
  FROM app.market_fill f
  WHERE f.seller_id = p_seller
    AND f.filled_at >= utc_day_start;

  IF sold_today + listed_open + p_order_total > 2500 THEN
    RETURN 'new accounts may list up to 2,500 coins per UTC day';
  END IF;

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
    band_low := greatest(1, floor(median_price * 0.80));
    band_high := greatest(1, ceil(median_price * 1.20));
    IF p_unit_price < band_low OR p_unit_price > band_high THEN
      RETURN 'listing price is outside the fair-market band for new accounts';
    END IF;
  ELSE
    SELECT d.kind, d.recipe_id, p.rarity
    INTO asset_kind, asset_recipe_id, rarity_val
    FROM app.asset_definition d
    LEFT JOIN app.printing p ON p.id = d.printing_id
    WHERE d.id = p_asset;

    IF asset_kind = 'pack' THEN
      BEGIN
        pack_quote := app.quote_packs(asset_recipe_id, 1);
        pack_unit_price := (pack_quote->>'unitPrice')::numeric;
      EXCEPTION WHEN OTHERS THEN
        pack_unit_price := 1000;
      END;
      rarity_floor := greatest(1, floor(coalesce(pack_unit_price, 1000) * 0.85));
    ELSE
      rarity_floor := CASE coalesce(rarity_val, 'common')
        WHEN 'common' THEN 15
        WHEN 'uncommon' THEN 50
        WHEN 'rare' THEN 250
        WHEN 'mythic' THEN 1000
        ELSE 15
      END;
    END IF;

    IF p_unit_price < rarity_floor THEN
      RETURN 'listing price is below the minimum floor for new accounts';
    END IF;
  END IF;

  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.check_restricted_market_sell(uuid, uuid, numeric, numeric)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.check_restricted_market_sell(uuid, uuid, numeric, numeric)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 2. Eliminate partial-fill 3% marketplace fee evasion
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.marketplace_fee_coins(
  p_unit_price numeric,
  p_order_total numeric
) RETURNS numeric
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT CASE
    WHEN p_unit_price IS NULL OR p_order_total IS NULL OR p_unit_price < 25 OR p_order_total <= 0
      THEN 0::numeric
    ELSE div(p_order_total * 3 + 99, 100)
  END
$$;

REVOKE ALL ON FUNCTION app.marketplace_fee_coins(numeric, numeric)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.marketplace_fee_coins(numeric, numeric)
  TO service_role, authenticated;

-- ---------------------------------------------------------------------------
-- 3. Harden app.create_listing (restricted-seller auto-cross cap + lock order)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.create_listing(
  p_actor uuid,
  p_asset uuid,
  p_quantity text,
  p_price text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  buyer_coin_inv uuid;
  seller_coin_inv uuid;
  total_qty numeric;
  total_ask numeric;
  ask_unit_price numeric;
  remaining_to_list numeric;
  filled_qty numeric := 0;
  matched_coins numeric := 0;
  total_fee_coins numeric := 0;
  cand record;
  ord app.market_buy_order;
  fill_qty numeric;
  order_total numeric;
  fee_coins numeric;
  seller_net numeric;
  next_remaining numeric;
  seller_restricted boolean := false;
  sell_restriction text;
  buyer_restricted boolean;
  fill_id uuid;
  fill_op uuid;
  listing_id uuid := NULL;
  rest_price numeric;
  list_op uuid;
  list_hold uuid;
  bundle jsonb;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'market_create',
    p_asset::text,
    jsonb_build_object('quantity', p_quantity, 'price', p_price)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF p_quantity IS NULL OR p_price IS NULL
    OR p_quantity !~ '^[1-9][0-9]{0,77}$'
    OR p_price !~ '^[1-9][0-9]{0,77}$'
    OR p_price::numeric < p_quantity::numeric
    OR NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = p_asset AND kind IN ('card', 'pack'))
  THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('listing', 'invalid whole-lot listing (minimum 1 coin per unit)')
    );
  END IF;

  total_qty := p_quantity::numeric;
  total_ask := p_price::numeric;
  ask_unit_price := ceil(total_ask / total_qty);
  remaining_to_list := total_qty;

  seller_restricted := app.account_trade_restricted(p_actor);
  IF seller_restricted THEN
    sell_restriction := app.check_restricted_market_sell(p_actor, p_asset, ask_unit_price, total_ask);
    IF sell_restriction IS NOT NULL THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object('restriction', sell_restriction)
      );
    END IF;
  END IF;

  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  SELECT id INTO seller_asset_inv
    FROM app.inventory_asset
    WHERE owner_id = seller_owner AND asset_definition_id = p_asset
    FOR NO KEY UPDATE;
  bundle := jsonb_build_array(jsonb_build_object('assetId', p_asset, 'quantity', p_quantity));
  IF seller_asset_inv IS NULL OR NOT app.bundle_available(seller_owner, bundle) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available assets'));
  END IF;

  -- Step 1: Select candidate buy order IDs without row locks, then acquire account pair
  -- locks BEFORE locking the buy order row to prevent AB-BA deadlocks with fill_buy_order.
  FOR cand IN
    SELECT id, buyer_id
    FROM app.market_buy_order
    WHERE asset_definition_id = p_asset
      AND state = 'open'
      AND remaining_quantity > 0
      AND buyer_id <> p_actor
      AND unit_price_coins >= ask_unit_price
    ORDER BY unit_price_coins DESC, created_at ASC, id ASC
    LIMIT 128
  LOOP
    EXIT WHEN remaining_to_list <= 0;

    IF NOT app.lock_contact_pair(p_actor, cand.buyer_id, true) THEN
      CONTINUE;
    END IF;

    SELECT * INTO ord
    FROM app.market_buy_order
    WHERE id = cand.id
      AND state = 'open'
      AND remaining_quantity > 0
    FOR UPDATE SKIP LOCKED;
    IF NOT FOUND THEN
      CONTINUE;
    END IF;

    fill_qty := least(remaining_to_list, ord.remaining_quantity);
    order_total := fill_qty * ord.unit_price_coins;

    -- For trade-restricted (new) sellers, never allow auto-crossing into an inflated
    -- buy order that exceeds their fair-market ceiling or 2,500 coins/UTC day cap.
    IF seller_restricted THEN
      IF app.check_restricted_market_sell(p_actor, p_asset, ord.unit_price_coins, order_total) IS NOT NULL THEN
        CONTINUE;
      END IF;
    END IF;

    fee_coins := app.marketplace_fee_coins(ord.unit_price_coins, order_total);
    seller_net := order_total - fee_coins;
    buyer_restricted := app.account_trade_restricted(ord.buyer_id);

    SELECT id INTO buyer_owner FROM app.asset_owner WHERE account_id = ord.buyer_id AND state = 'active';
    IF buyer_owner IS NULL THEN
      CONTINUE;
    END IF;

    PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[p_asset, coin]);
    IF NOT app.bundle_available(seller_owner, jsonb_build_array(jsonb_build_object('assetId', p_asset, 'quantity', fill_qty::text)))
      OR NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', order_total::text)), ord.hold_id)
    THEN
      CONTINUE;
    END IF;

    fill_id := gen_random_uuid();
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('market_purchase', fill_id::text, 'market_fill', p_actor, clock_timestamp(), 'pending')
    RETURNING id INTO fill_op;

    next_remaining := ord.remaining_quantity - fill_qty;
    IF next_remaining = 0 THEN
      UPDATE app.asset_hold SET state = 'consumed' WHERE id = ord.hold_id;
    ELSE
      UPDATE app.hold_line SET quantity = next_remaining * ord.unit_price_coins WHERE hold_id = ord.hold_id;
    END IF;

    SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = p_asset;
    SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = p_asset;
    SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
    SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES
      (fill_op, seller_asset_inv, 'debit', fill_qty, 'exchange', fill_id::text),
      (fill_op, buyer_coin_inv, 'debit', order_total, 'exchange', fill_id::text),
      (fill_op, buyer_asset_inv, 'credit', fill_qty, 'exchange', fill_id::text);
    IF seller_net > 0 THEN
      INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (fill_op, seller_coin_inv, 'credit', seller_net, 'exchange', fill_id::text);
    END IF;

    IF next_remaining = 0 THEN
      UPDATE app.market_buy_order
      SET remaining_quantity = 0, state = 'filled', revision = revision + 1, updated_at = clock_timestamp()
      WHERE id = ord.id;
    ELSE
      UPDATE app.market_buy_order
      SET remaining_quantity = next_remaining, revision = revision + 1, updated_at = clock_timestamp()
      WHERE id = ord.id;
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = fill_op;
    INSERT INTO app.market_fill(
      id, buy_order_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
      order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
    ) VALUES (
      fill_id, ord.id, p_actor, ord.buyer_id, p_asset, fill_qty, ord.unit_price_coins,
      order_total, fee_coins, seller_net, fill_op, buyer_restricted, seller_restricted
    );

    remaining_to_list := remaining_to_list - fill_qty;
    filled_qty := filled_qty + fill_qty;
    matched_coins := matched_coins + order_total;
    total_fee_coins := total_fee_coins + fee_coins;
  END LOOP;

  -- Step 2: Rest any unfilled quantity on the order book as a normal market_listing.
  IF remaining_to_list > 0 THEN
    listing_id := gen_random_uuid();
    rest_price := greatest(remaining_to_list, ceil((total_ask * remaining_to_list) / total_qty));
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('market_listing', listing_id::text, 'market_listing', p_actor, clock_timestamp(), 'pending')
    RETURNING id INTO list_op;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (seller_owner, 'listing', listing_id::text, 'held', list_op)
    RETURNING id INTO list_hold;
    INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity)
    VALUES (list_hold, seller_asset_inv, remaining_to_list);
    INSERT INTO app.market_listing(id, seller_id, asset_definition_id, hold_id, quantity, remaining_quantity, total_price_coins, fee_coins, state, revision)
    VALUES (listing_id, p_actor, p_asset, list_hold, remaining_to_list, remaining_to_list, rest_price, 0, 'listed', 1);
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = list_op;
    UPDATE app.command_receipt SET operation_id = list_op WHERE id = receipt.id;
  ELSIF fill_op IS NOT NULL THEN
    UPDATE app.command_receipt SET operation_id = fill_op WHERE id = receipt.id;
  END IF;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', coalesce(listing_id, fill_id))
  );
END $$;

REVOKE ALL ON FUNCTION app.create_listing(uuid, uuid, text, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.create_listing(uuid, uuid, text, text, uuid)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 4. Fix AB-BA deadlock lock order in app.place_buy_order
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.place_buy_order(
  p_actor uuid,
  p_asset uuid,
  p_quantity text,
  p_unit_price text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  buyer_owner uuid;
  seller_owner uuid;
  coin uuid;
  buyer_coin_inv uuid;
  seller_coin_inv uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  qty numeric;
  unit_price numeric;
  max_escrow numeric;
  remaining_to_bid numeric;
  filled_qty numeric := 0;
  spent_coins numeric := 0;
  total_fee_coins numeric := 0;
  buyer_restricted boolean;
  restriction_error text;
  cand record;
  lst app.market_listing;
  listing_unit_price numeric;
  fill_qty numeric;
  order_total numeric;
  fee_coins numeric;
  seller_net numeric;
  next_remaining numeric;
  fill_id uuid;
  fill_op uuid;
  order_id uuid := NULL;
  rest_escrow numeric;
  order_op uuid;
  order_hold uuid;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'market_buy_order_create',
    p_asset::text,
    jsonb_build_object('quantity', p_quantity, 'unitPrice', p_unit_price)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF p_quantity IS NULL OR p_unit_price IS NULL
    OR p_quantity !~ '^[1-9][0-9]{0,77}$'
    OR p_unit_price !~ '^[1-9][0-9]{0,77}$'
    OR NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = p_asset AND kind IN ('card', 'pack'))
  THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'invalid buy order parameters'));
  END IF;

  qty := p_quantity::numeric;
  unit_price := p_unit_price::numeric;
  max_escrow := qty * unit_price;
  IF max_escrow >= power(10::numeric, 78) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'escrow exceeds precision'));
  END IF;

  buyer_restricted := app.account_trade_restricted(p_actor);
  IF buyer_restricted THEN
    restriction_error := app.check_restricted_market_buy(p_actor, p_asset, unit_price, max_escrow, false);
    IF restriction_error IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
    END IF;
  END IF;

  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  buyer_coin_inv := app.ensure_inventory(buyer_owner, coin);
  PERFORM id FROM app.inventory_asset WHERE id = buyer_coin_inv FOR NO KEY UPDATE;
  IF NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', max_escrow::text))) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins'));
  END IF;

  remaining_to_bid := qty;

  -- Step 1: Select candidate listing IDs without locks, then acquire account pair locks
  -- BEFORE locking the listing row to prevent AB-BA deadlocks with buy_listing.
  FOR cand IN
    SELECT id, seller_id
    FROM app.market_listing
    WHERE asset_definition_id = p_asset
      AND state = 'listed'
      AND remaining_quantity > 0
      AND seller_id <> p_actor
      AND mod(total_price_coins, quantity) = 0
      AND (total_price_coins / quantity) <= unit_price
    ORDER BY (total_price_coins / quantity) ASC, id ASC
    LIMIT 128
  LOOP
    EXIT WHEN remaining_to_bid <= 0;

    IF NOT app.lock_contact_pair(p_actor, cand.seller_id, true) THEN
      CONTINUE;
    END IF;

    SELECT * INTO lst
    FROM app.market_listing
    WHERE id = cand.id
      AND state = 'listed'
      AND remaining_quantity > 0
    FOR UPDATE SKIP LOCKED;
    IF NOT FOUND THEN
      CONTINUE;
    END IF;

    listing_unit_price := lst.total_price_coins / lst.quantity;
    fill_qty := least(remaining_to_bid, lst.remaining_quantity);
    order_total := fill_qty * listing_unit_price;
    fee_coins := app.marketplace_fee_coins(listing_unit_price, order_total);
    seller_net := order_total - fee_coins;

    SELECT id INTO seller_owner FROM app.asset_owner WHERE account_id = lst.seller_id AND state = 'active';
    IF seller_owner IS NULL THEN
      CONTINUE;
    END IF;

    PERFORM app.prepare_exchange_inventory(buyer_owner, seller_owner, ARRAY[p_asset, coin]);
    IF NOT app.bundle_available(seller_owner, jsonb_build_array(jsonb_build_object('assetId', p_asset, 'quantity', fill_qty::text)), lst.hold_id)
      OR NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', order_total::text)))
    THEN
      CONTINUE;
    END IF;

    fill_id := gen_random_uuid();
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('market_purchase', fill_id::text, 'market_fill', p_actor, clock_timestamp(), 'pending')
    RETURNING id INTO fill_op;

    next_remaining := lst.remaining_quantity - fill_qty;
    IF next_remaining = 0 THEN
      UPDATE app.asset_hold SET state = 'consumed' WHERE id = lst.hold_id;
    ELSE
      UPDATE app.hold_line SET quantity = next_remaining WHERE hold_id = lst.hold_id;
    END IF;

    SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = p_asset;
    SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = p_asset;
    SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
    SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES
      (fill_op, seller_asset_inv, 'debit', fill_qty, 'exchange', fill_id::text),
      (fill_op, buyer_coin_inv, 'debit', order_total, 'exchange', fill_id::text),
      (fill_op, buyer_asset_inv, 'credit', fill_qty, 'exchange', fill_id::text);
    IF seller_net > 0 THEN
      INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (fill_op, seller_coin_inv, 'credit', seller_net, 'exchange', fill_id::text);
    END IF;

    IF next_remaining = 0 THEN
      UPDATE app.market_listing
      SET remaining_quantity = 0, state = 'sold', fee_coins = lst.fee_coins + fee_coins, revision = revision + 1, updated_at = clock_timestamp()
      WHERE id = lst.id;
    ELSE
      UPDATE app.market_listing
      SET remaining_quantity = next_remaining, fee_coins = lst.fee_coins + fee_coins, revision = revision + 1, updated_at = clock_timestamp()
      WHERE id = lst.id;
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = fill_op;
    INSERT INTO app.market_fill(
      id, listing_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
      order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
    ) VALUES (
      fill_id, lst.id, lst.seller_id, p_actor, p_asset, fill_qty, listing_unit_price,
      order_total, fee_coins, seller_net, fill_op, buyer_restricted, false
    );

    remaining_to_bid := remaining_to_bid - fill_qty;
    filled_qty := filled_qty + fill_qty;
    spent_coins := spent_coins + order_total;
    total_fee_coins := total_fee_coins + fee_coins;
  END LOOP;

  -- Step 2: Escrow only the remaining unfilled buy-order quantity.
  IF remaining_to_bid > 0 THEN
    order_id := gen_random_uuid();
    rest_escrow := remaining_to_bid * unit_price;
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('market_buy_order', order_id::text, 'market_buy_order', p_actor, clock_timestamp(), 'pending')
    RETURNING id INTO order_op;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (buyer_owner, 'market_buy_order', order_id::text, 'held', order_op)
    RETURNING id INTO order_hold;
    INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity)
    VALUES (order_hold, buyer_coin_inv, rest_escrow);
    INSERT INTO app.market_buy_order(id, buyer_id, asset_definition_id, hold_id, quantity, remaining_quantity, unit_price_coins, state, revision)
    VALUES (order_id, p_actor, p_asset, order_hold, remaining_to_bid, remaining_to_bid, unit_price, 'open', 1);
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = order_op;
    UPDATE app.command_receipt SET operation_id = order_op WHERE id = receipt.id;
  ELSIF fill_op IS NOT NULL THEN
    UPDATE app.command_receipt SET operation_id = fill_op WHERE id = receipt.id;
  END IF;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', coalesce(order_id, fill_id),
      'orderId', order_id,
      'filledQuantity', filled_qty::text,
      'remainingOrderQuantity', remaining_to_bid::text,
      'spentCoins', spent_coins::text,
      'feeCoins', total_fee_coins::text
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.place_buy_order(uuid, uuid, text, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.place_buy_order(uuid, uuid, text, text, uuid)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 5. Harden app.send_dm_attachment (DM-only, block list, active state, bounds)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.send_dm_attachment(
  p_conversation uuid,
  p_body text,
  p_attachment jsonb,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  other_account uuid;
  conv_kind text;
  authority jsonb;
  msg app.message;
  clean_body text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM id FROM app.account WHERE id = actor AND state = 'active' FOR KEY SHARE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_conversation IS NULL OR p_request IS NULL OR p_attachment IS NULL
     OR jsonb_typeof(p_attachment) <> 'object'
     OR p_attachment->>'kind' NOT IN ('trade_invite', 'game_invite')
     OR octet_length(p_attachment::text) > 4096
     OR (p_body IS NOT NULL AND char_length(p_body) > 1000) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'invalid'));
  END IF;

  SELECT c.kind INTO conv_kind
  FROM app.conversation c
  JOIN app.conversation_member m
    ON m.conversation_id = c.id AND m.account_id = actor
  WHERE c.id = p_conversation;
  IF conv_kind IS DISTINCT FROM 'dm' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversation', 'unavailable'));
  END IF;

  SELECT m.account_id INTO other_account
  FROM app.conversation_member m
  WHERE m.conversation_id = p_conversation
    AND m.account_id <> actor
  LIMIT 1;
  IF other_account IS NULL
     OR NOT app.lock_active_contact_accounts(actor, other_account)
     OR NOT app.contact_allowed(actor, other_account) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('contact', 'unavailable'));
  END IF;

  clean_body := COALESCE(
    NULLIF(btrim(COALESCE(p_body, '')), ''),
    CASE WHEN p_attachment->>'kind' = 'trade_invite' THEN 'Sent a trade invite' ELSE 'Sent a game invite' END
  );

  INSERT INTO app.message(conversation_id, sender_id, send_request_ref, body, attachment, sent_at)
  VALUES (
    p_conversation,
    actor,
    p_request::text,
    clean_body,
    p_attachment,
    statement_timestamp()
  )
  ON CONFLICT (sender_id, send_request_ref) DO NOTHING
  RETURNING * INTO msg;

  IF msg.id IS NULL THEN
    SELECT * INTO msg
    FROM app.message
    WHERE sender_id = actor AND send_request_ref = p_request::text;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'id', msg.id,
      'conversationId', msg.conversation_id,
      'senderId', msg.sender_id,
      'body', msg.body,
      'attachment', msg.attachment,
      'sentAt', msg.sent_at
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.send_dm_attachment(uuid, text, jsonb, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.send_dm_attachment(uuid, text, jsonb, uuid)
  TO authenticated, service_role;

-- ---------------------------------------------------------------------------
-- 6. Event participant deck-ownership guard & deletion_pending write-freeze triggers
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.guard_event_participant_integrity() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev_play_mode text;
  ev_host_account_id uuid;
  ev_share_host_decks boolean;
  deck_owner uuid;
  deck_mode text;
BEGIN
  IF TG_OP = 'INSERT' AND NEW.controller_kind = 'human' AND NEW.account_id IS NOT NULL THEN
    PERFORM 1 FROM app.account WHERE id = NEW.account_id AND state = 'active';
    IF NOT FOUND THEN
      RAISE EXCEPTION 'account is not active';
    END IF;
  END IF;

  IF NEW.deck_revision_id IS NOT NULL
     AND NEW.controller_kind = 'human'
     AND NEW.account_id IS NOT NULL THEN
    SELECT e.play_mode, e.host_account_id, e.share_host_decks
    INTO ev_play_mode, ev_host_account_id, ev_share_host_decks
    FROM app.event e
    WHERE e.id = NEW.event_id;

    SELECT d.account_id, d.mode
    INTO deck_owner, deck_mode
    FROM app.deck_revision dr
    JOIN app.deck d ON d.id = dr.deck_id
    WHERE dr.id = NEW.deck_revision_id;

    IF deck_owner IS NULL THEN
      RAISE EXCEPTION 'deck revision not found';
    END IF;
    IF deck_owner <> NEW.account_id
       AND NOT (coalesce(ev_share_host_decks, false) AND deck_owner = ev_host_account_id) THEN
      RAISE EXCEPTION 'deck revision does not belong to participant';
    END IF;
    IF ev_play_mode IS NOT NULL AND deck_mode IS DISTINCT FROM ev_play_mode THEN
      RAISE EXCEPTION 'deck revision mode does not match event play mode';
    END IF;
  END IF;

  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS event_participant_integrity_guard ON app.event_participant;
CREATE TRIGGER event_participant_integrity_guard
  BEFORE INSERT OR UPDATE ON app.event_participant
  FOR EACH ROW EXECUTE FUNCTION app.guard_event_participant_integrity();

CREATE OR REPLACE FUNCTION app.guard_active_account_on_cube_insert() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM 1 FROM app.account WHERE id = NEW.account_id AND state = 'active';
  IF NOT FOUND THEN
    RAISE EXCEPTION 'account is not active';
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS cube_active_account_guard ON app.cube;
CREATE TRIGGER cube_active_account_guard
  BEFORE INSERT ON app.cube
  FOR EACH ROW EXECUTE FUNCTION app.guard_active_account_on_cube_insert();

CREATE OR REPLACE FUNCTION app.guard_active_account_on_trade_session_insert() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM 1 FROM app.account WHERE id = NEW.initiator_id AND state = 'active';
  IF NOT FOUND THEN
    RAISE EXCEPTION 'initiator account is not active';
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS trade_session_active_account_guard ON app.trade_session;
CREATE TRIGGER trade_session_active_account_guard
  BEFORE INSERT ON app.trade_session
  FOR EACH ROW EXECUTE FUNCTION app.guard_active_account_on_trade_session_insert();

-- ---------------------------------------------------------------------------
-- 7. Unify Daily Quests, League Milestones & Welcome Milestones:
--    any Collection Play game (matchmade, friend rooms, or AI bots) counts.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.drain_actor_quest_activity(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  rec record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  FOR rec IN
    SELECT DISTINCT g.id AS game_id
    FROM app.match_seat ms
    JOIN app.match m ON m.id = ms.match_id
    JOIN app.game g ON g.match_id = m.id
    WHERE ms.account_id = p_actor
      AND ms.controller_kind = 'human'
      AND m.mode = 'collection'
      AND EXISTS (
        SELECT 1
        FROM app.game_event e
        LEFT JOIN app.activity_consumer_cursor c
          ON c.consumer_key = 'quests-v1' AND c.game_id = g.id
        WHERE e.game_id = g.id
          AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
      )
    LIMIT 20
  LOOP
    PERFORM app.consume_quest_game_activity(rec.game_id, 500);
  END LOOP;
END $$;

CREATE OR REPLACE FUNCTION app.drain_actor_milestone_activity(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  rec record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  FOR rec IN
    SELECT DISTINCT g.id AS game_id
    FROM app.match_seat ms
    JOIN app.match m ON m.id = ms.match_id
    JOIN app.game g ON g.match_id = m.id
    WHERE ms.account_id = p_actor
      AND ms.controller_kind = 'human'
      AND m.mode = 'collection'
      AND EXISTS (
        SELECT 1
        FROM app.game_event e
        LEFT JOIN app.activity_consumer_cursor c
          ON c.consumer_key = 'milestones-v1' AND c.game_id = g.id
        WHERE e.game_id = g.id
          AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
      )
    LIMIT 20
  LOOP
    PERFORM app.consume_milestone_game_activity(rec.game_id, 500);
  END LOOP;
END $$;

CREATE OR REPLACE FUNCTION app.evaluate_account_welcome_milestones(p_actor uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  qualifying_games integer;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
  step record;
  awarded integer := 0;
BEGIN
  IF p_actor IS NULL THEN
    RETURN 0;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('welcome_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN 0;
  END IF;

  SELECT coalesce(count(DISTINCT g.id), 0)::integer INTO qualifying_games
  FROM app.match_seat ms
  JOIN app.match m ON m.id = ms.match_id
  JOIN app.game g ON g.match_id = m.id
  JOIN app.game_result gr ON gr.game_id = g.id
  WHERE ms.account_id = p_actor
    AND ms.controller_kind = 'human'
    AND m.mode = 'collection';

  IF qualifying_games < 1 THEN
    RETURN 0;
  END IF;

  SELECT id INTO owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  IF owner IS NULL THEN
    RETURN 0;
  END IF;

  PERFORM app.lock_asset_account_for_write(owner);
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  inventory := app.ensure_inventory(owner, coin);

  FOR step IN
    SELECT * FROM (VALUES (1, 1000::numeric), (3, 1500::numeric), (6, 2000::numeric), (10, 2500::numeric), (15, 3000::numeric)) AS t(games_req, coins)
  LOOP
    IF qualifying_games >= step.games_req AND NOT EXISTS (
      SELECT 1 FROM app.welcome_milestone_payout
      WHERE account_id = p_actor AND milestone_games = step.games_req
    ) THEN
      INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
      VALUES (
        'welcome_milestone',
        p_actor::text || ':' || step.games_req::text,
        'welcome_milestone_v1',
        p_actor,
        clock_timestamp(),
        'pending'
      )
      RETURNING id INTO operation;

      INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (
        operation,
        inventory,
        'credit',
        step.coins,
        'welcome_milestone_v1',
        p_actor::text || ':' || step.games_req::text
      );

      UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

      INSERT INTO app.welcome_milestone_payout(account_id, milestone_games, reward_coins, operation_id)
      VALUES (p_actor, step.games_req, step.coins, operation);

      awarded := awarded + 1;
    END IF;
  END LOOP;

  RETURN awarded;
END $$;

COMMIT;
