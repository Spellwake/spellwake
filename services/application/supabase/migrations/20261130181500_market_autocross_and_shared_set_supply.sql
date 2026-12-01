-- Server-side Marketplace auto-crossing (maker-price execution with price improvement
-- for incoming taker, zero coin leakage, strict buyer_id <> seller_id self-trade prevention)
-- AND Shared Multi-SKU Set Supply Pool (`app.set_supply_pool`) so every authentic Magic
-- product line of a set draws `pack_equivalent_units` from one MAU-proportional Smooth V2 pool.
BEGIN;

-- ============================================================================
-- 1. MARKETPLACE AUTO-CROSSING: create_listing & place_buy_order
-- ============================================================================

-- Incoming sell listing auto-crosses against resting open buy orders whose
-- unit_price_coins >= ceil(p_price / p_quantity), best price first (FIFO tie-break).
-- Fills execute at the resting buyer's bid price (price improvement for the seller;
-- exact buyer escrow is consumed with zero leftover rebate complexity and 3% seller burn).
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
  ord app.market_buy_order;
  fill_qty numeric;
  order_total numeric;
  fee_coins numeric;
  seller_net numeric;
  next_remaining numeric;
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
  IF app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('restriction', 'marketplace selling unlocks at account maturity (7 days and 25 real matchmade PvP games)')
    );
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
  -- Never cross below the seller's per-unit floor.
  ask_unit_price := ceil(total_ask / total_qty);
  remaining_to_list := total_qty;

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

  -- Step 1: Auto-cross against resting open buy orders (highest bid first, FIFO).
  FOR ord IN
    SELECT *
    FROM app.market_buy_order
    WHERE asset_definition_id = p_asset
      AND state = 'open'
      AND remaining_quantity > 0
      AND buyer_id <> p_actor
      AND unit_price_coins >= ask_unit_price
    ORDER BY unit_price_coins DESC, created_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    EXIT WHEN remaining_to_list <= 0;

    IF NOT app.lock_contact_pair(p_actor, ord.buyer_id, true) THEN
      CONTINUE;
    END IF;
    IF ord.state <> 'open' OR ord.remaining_quantity <= 0 THEN
      CONTINUE;
    END IF;

    fill_qty := least(remaining_to_list, ord.remaining_quantity);
    order_total := fill_qty * ord.unit_price_coins;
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
      order_total, fee_coins, seller_net, fill_op, buyer_restricted, false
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
    jsonb_build_object(
      'resourceId', coalesce(listing_id, fill_id),
      'listingId', listing_id,
      'filledQuantity', filled_qty::text,
      'remainingListedQuantity', remaining_to_list::text,
      'matchedCoins', matched_coins::text,
      'feeCoins', total_fee_coins::text
    )
  );
END $$;

-- Incoming buy order auto-crosses against resting unit-priced listings whose
-- (total_price_coins / quantity) <= p_unit_price, lowest ask first (FIFO tie-break).
-- Fills execute at the resting seller's ask price (price improvement for the buyer;
-- buyer keeps the saved difference un-escrowed).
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
  buyer_asset_inv uuid;
  seller_asset_inv uuid;
  qty numeric;
  unit_price numeric;
  max_escrow numeric;
  remaining_to_bid numeric;
  filled_qty numeric := 0;
  spent_coins numeric := 0;
  total_fee_coins numeric := 0;
  buyer_restricted boolean;
  restriction_error text;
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

  -- Step 1: Auto-cross against resting unit-priced listings (lowest ask first, FIFO).
  FOR lst IN
    SELECT *
    FROM app.market_listing
    WHERE asset_definition_id = p_asset
      AND state = 'listed'
      AND remaining_quantity > 0
      AND seller_id <> p_actor
      AND mod(total_price_coins, quantity) = 0
      AND (total_price_coins / quantity) <= unit_price
    ORDER BY (total_price_coins / quantity) ASC, created_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    EXIT WHEN remaining_to_bid <= 0;

    IF NOT app.lock_contact_pair(p_actor, lst.seller_id, true) THEN
      CONTINUE;
    END IF;
    IF lst.state <> 'listed' OR lst.remaining_quantity <= 0 THEN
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

-- ============================================================================
-- 2. SHARED MULTI-SKU SET SUPPLY POOL (Smooth V2 across all 22 product lines)
-- ============================================================================

CREATE TABLE app.set_supply_pool (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  set_code text NOT NULL CHECK (set_code ~ '^[A-Za-z0-9]{2,16}$'),
  origin text NOT NULL CHECK (origin IN ('baseline', 'introduction', 'quarterly', 'surge', 'clearance')),
  release_ref text NOT NULL UNIQUE CHECK (length(btrim(release_ref)) BETWEEN 1 AND 200),
  starting_pack_units bigint NOT NULL CHECK (starting_pack_units > 0),
  remaining_pack_units bigint NOT NULL CHECK (remaining_pack_units >= 0 AND remaining_pack_units <= starting_pack_units),
  normal_pack_units bigint NOT NULL CHECK (normal_pack_units > 0),
  relative_supply_ratio_bps integer NOT NULL DEFAULT 10000 CHECK (relative_supply_ratio_bps BETWEEN 100 AND 10000),
  unlocked_pack_units bigint NOT NULL CHECK (unlocked_pack_units >= 0 AND unlocked_pack_units <= starting_pack_units),
  state text NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'exhausted', 'retired')),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX set_supply_pool_active_set_idx
  ON app.set_supply_pool (upper(set_code), created_at DESC)
  WHERE state = 'active';

ALTER TABLE app.set_supply_pool ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.set_supply_pool FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.set_supply_pool FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, set_code, origin, release_ref, starting_pack_units, remaining_pack_units, normal_pack_units, relative_supply_ratio_bps, unlocked_pack_units, state, created_at)
  ON app.set_supply_pool TO authenticated;
GRANT SELECT ON app.set_supply_pool TO service_role;

CREATE POLICY authenticated_set_supply_pool_read ON app.set_supply_pool
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- Publish a shared set-level supply pool covering every active app.sealed_product SKU for p_set_code.
CREATE FUNCTION app.publish_set_supply_pool(
  p_set_code text,
  p_starting_pack_units bigint,
  p_normal_pack_units bigint,
  p_ratio_bps integer,
  p_unlocked_pack_units bigint,
  p_origin text,
  p_release_ref text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  norm_set text := upper(btrim(coalesce(p_set_code, '')));
  sku_count integer;
  pool_id uuid;
BEGIN
  IF norm_set = '' OR p_starting_pack_units IS NULL OR p_starting_pack_units <= 0
    OR p_normal_pack_units IS NULL OR p_normal_pack_units <= 0
    OR p_unlocked_pack_units IS NULL OR p_unlocked_pack_units < 0 OR p_unlocked_pack_units > p_starting_pack_units
  THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pool', 'invalid set supply pool parameters'));
  END IF;

  SELECT count(*) INTO sku_count
  FROM app.sealed_product
  WHERE upper(set_code) = norm_set AND active;

  IF sku_count = 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('setCode', 'no active sealed products for set'));
  END IF;

  INSERT INTO app.set_supply_pool(
    set_code, origin, release_ref, starting_pack_units, remaining_pack_units,
    normal_pack_units, relative_supply_ratio_bps, unlocked_pack_units, state
  ) VALUES (
    norm_set, p_origin, p_release_ref, p_starting_pack_units, p_starting_pack_units,
    p_normal_pack_units, coalesce(p_ratio_bps, 10000), p_unlocked_pack_units, 'active'
  )
  ON CONFLICT (release_ref) DO UPDATE SET updated_at = app.set_supply_pool.updated_at
  RETURNING id INTO pool_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'poolId', pool_id,
      'setCode', norm_set,
      'skuCount', sku_count,
      'startingPackUnits', p_starting_pack_units
    )
  );
END $$;

-- Exact Smooth V2 multi-unit quote helper matching Rust `sealed_products::quote_sealed_product_coins`.
CREATE FUNCTION app.quote_set_pool_sku_coins(
  p_base_price_coins numeric,
  p_pack_equivalent_units integer,
  p_quantity integer,
  p_starting_units bigint,
  p_remaining_units bigint
) RETURNS numeric
LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = '' AS $$
DECLARE
  units_needed bigint := p_pack_equivalent_units::bigint * p_quantity::bigint;
  w numeric := p_starting_units::numeric;
  r numeric;
  m_num numeric;
  m_den numeric;
  step_num numeric;
  step_den numeric;
  total_coins numeric := 0;
  i bigint;
BEGIN
  IF p_base_price_coins <= 0 OR p_pack_equivalent_units <= 0 OR p_quantity <= 0
    OR p_starting_units <= 0 OR p_remaining_units < units_needed OR units_needed > 1000
  THEN
    RETURN NULL;
  END IF;

  FOR i IN 0..(units_needed - 1) LOOP
    r := (p_remaining_units - i)::numeric;
    IF r * 10 >= w * 3 THEN
      m_num := 2 * w - r;
      m_den := w;
    ELSE
      m_num := 21 * w * w - 66 * w * r + 100 * r * r;
      m_den := 6 * w * w;
    END IF;
    step_num := p_base_price_coins * m_num;
    step_den := p_pack_equivalent_units::numeric * m_den;
    total_coins := total_coins + ceil(step_num / step_den);
  END LOOP;

  RETURN total_coins;
END $$;

-- Authenticated read RPC returning active shared set pools + every SKU available from each pool.
CREATE FUNCTION app.read_set_supply_shop(p_set_code text DEFAULT NULL) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  norm_set text := nullif(upper(btrim(coalesce(p_set_code, ''))), '');
  pools jsonb;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'poolId', p.id,
    'setCode', p.set_code,
    'origin', p.origin,
    'startingPackUnits', p.starting_pack_units,
    'remainingPackUnits', p.remaining_pack_units,
    'unlockedPackUnits', p.unlocked_pack_units,
    'relativeSupplyRatioBps', p.relative_supply_ratio_bps,
    'products', (
      SELECT coalesce(jsonb_agg(jsonb_build_object(
        'id', sp.id,
        'skuKey', sp.sku_key,
        'title', sp.title,
        'productLine', sp.product_line,
        'physicalModelKind', sp.physical_model_kind,
        'msrpUsdCents', sp.msrp_usd_cents,
        'basePriceCoins', sp.base_price_coins::text,
        'packEquivalentUnits', sp.pack_equivalent_units,
        'availableQuantity', floor(least(p.remaining_pack_units, p.unlocked_pack_units)::numeric / sp.pack_equivalent_units::numeric),
        'unitQuoteCoins', app.quote_set_pool_sku_coins(
          sp.base_price_coins,
          sp.pack_equivalent_units,
          1,
          p.starting_pack_units,
          p.remaining_pack_units
        )::text
      ) ORDER BY sp.pack_equivalent_units ASC, sp.sku_key ASC), '[]'::jsonb)
      FROM app.sealed_product sp
      WHERE upper(sp.set_code) = upper(p.set_code) AND sp.active
    )
  ) ORDER BY p.created_at DESC, p.set_code ASC), '[]'::jsonb)
  INTO pools
  FROM app.set_supply_pool p
  WHERE p.state = 'active'
    AND (norm_set IS NULL OR upper(p.set_code) = norm_set);

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('pools', pools));
END $$;

REVOKE ALL ON FUNCTION app.publish_set_supply_pool(text, bigint, bigint, integer, bigint, text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.publish_set_supply_pool(text, bigint, bigint, integer, bigint, text, text) TO service_role;

REVOKE ALL ON FUNCTION app.quote_set_pool_sku_coins(numeric, integer, integer, bigint, bigint)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.quote_set_pool_sku_coins(numeric, integer, integer, bigint, bigint) TO service_role, authenticated;

REVOKE ALL ON FUNCTION app.read_set_supply_shop(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_set_supply_shop(text) TO authenticated;

COMMIT;
