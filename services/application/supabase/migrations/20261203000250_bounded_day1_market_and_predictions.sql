-- Bounded Day-1 Marketplace Selling & Small-Stakes Predictions for trade-restricted
-- accounts: replaces hard 7-day lockouts with silent anti-bot guardrails
-- (fair-market price band / rarity floors, 5 active listings, 2,500 coins/day sell cap;
-- 3 open prediction orders, 500 coins/day exposure cap).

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
    count(DISTINCT (f.buyer_id, f.seller_id)),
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

CREATE OR REPLACE FUNCTION app.check_restricted_prediction_order(
  p_actor uuid,
  p_order_cost numeric
) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  utc_day_start timestamptz := date_trunc('day', clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC';
  open_orders bigint := 0;
  exposure_today numeric := 0;
BEGIN
  SELECT count(*)
  INTO open_orders
  FROM app.prediction_order o
  WHERE o.account_id = p_actor
    AND o.state = 'open';

  IF open_orders >= 3 THEN
    RETURN 'new accounts may hold at most 3 open prediction orders';
  END IF;

  SELECT coalesce(sum(o.limit_cost_coins * o.quantity), 0)
  INTO exposure_today
  FROM app.prediction_order o
  WHERE o.account_id = p_actor
    AND o.accepted_at >= utc_day_start;

  IF exposure_today + p_order_cost > 500 THEN
    RETURN 'new accounts may place up to 500 coins in prediction orders per UTC day';
  END IF;

  RETURN NULL;
END $$;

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
  -- Never cross below the seller's per-unit floor.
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

CREATE OR REPLACE FUNCTION app.place_prediction_order(
  p_actor uuid,
  p_market uuid,
  p_side text,
  p_limit text,
  p_quantity text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  market app.prediction_market;
  owner uuid;
  coin uuid;
  inventory uuid;
  available numeric;
  limit_cost numeric;
  quantity numeric;
  reserve numeric;
  pred_restriction text;
  operation uuid;
  hold uuid;
  created uuid := gen_random_uuid();
  candidate app.prediction_order;
  needed numeric;
  take numeric;
  pair uuid;
  match_operation uuid;
  yes_cost numeric;
  no_cost numeric;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'prediction_order', p_market::text, jsonb_build_object('side', p_side, 'limit', p_limit, 'quantity', p_quantity));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF p_side IS NULL OR p_side NOT IN ('yes', 'no') OR p_limit IS NULL OR p_limit !~ '^[1-9][0-9]?$'
  OR p_quantity IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'invalid whole-contract bid'));
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.prediction_market WHERE id = p_market) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('market', 'prediction market unavailable'));
  END IF;
  market := app.lock_prediction_market(p_market, p_actor);
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_actor AND state = 'active') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF market.state <> 'open' OR clock_timestamp() >= market.trading_closes_at THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('market', 'prediction trading is closed'));
  END IF;
  IF (SELECT count(*) FROM app.prediction_order WHERE market_id = p_market) >= market.order_capacity THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('market', 'prediction order capacity reached'));
  END IF;
  limit_cost := p_limit::numeric;
  quantity := p_quantity::numeric;
  reserve := limit_cost * quantity;
  IF reserve >= power(10::numeric, 78) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('quantity', 'reservation exceeds supported precision'));
  END IF;
  IF app.account_trade_restricted(p_actor) THEN
    pred_restriction := app.check_restricted_prediction_order(p_actor, reserve);
    IF pred_restriction IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', pred_restriction));
    END IF;
  END IF;
  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  inventory := app.ensure_inventory(owner, coin);
  PERFORM id FROM app.inventory_asset WHERE id = inventory FOR NO KEY UPDATE;
  SELECT a.available INTO available FROM app.asset_availability a WHERE a.id = inventory;
  IF available < reserve THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins')); END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('prediction_order', created::text, 'prediction_order', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
  VALUES (owner, 'prediction', created::text, 'held', operation) RETURNING id INTO hold;
  INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, inventory, reserve);
  INSERT INTO app.prediction_order(id, market_id, account_id, hold_id, side, limit_cost_coins, quantity, filled_quantity, accepted_sequence, state, accepted_at)
  VALUES (created, p_market, p_actor, hold, p_side, limit_cost, quantity, 0, market.next_order_sequence, 'open', clock_timestamp());
  UPDATE app.prediction_market SET next_order_sequence = next_order_sequence + 1, orders_revision = orders_revision + 1 WHERE id = p_market;

  needed := quantity;
  FOR candidate IN
    SELECT * FROM app.prediction_order
    WHERE market_id = p_market AND side <> p_side AND state = 'open'
      AND limit_cost_coins + limit_cost >= 100 AND account_id <> p_actor
    ORDER BY limit_cost_coins DESC, accepted_sequence FOR NO KEY UPDATE
  LOOP
    EXIT WHEN needed = 0;
    IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = candidate.account_id AND state = 'active') THEN
      PERFORM app.cancel_prediction_unfilled(candidate.id, 'closed'); CONTINUE;
    END IF;
    take := least(needed, candidate.quantity - candidate.filled_quantity);
    IF p_side = 'yes' THEN no_cost := take * candidate.limit_cost_coins; yes_cost := take * 100 - no_cost;
    ELSE yes_cost := take * candidate.limit_cost_coins; no_cost := take * 100 - yes_cost; END IF;
    pair := gen_random_uuid();
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('prediction_match', pair::text, 'prediction_match', p_actor, clock_timestamp(), 'pending') RETURNING id INTO match_operation;
    INSERT INTO app.prediction_pair(id, market_id, yes_order_id, no_order_id, quantity, fixed_payout_coins, yes_actual_cost_coins, no_actual_cost_coins, match_operation_id, matched_at)
    VALUES (pair, p_market, CASE WHEN p_side = 'yes' THEN created ELSE candidate.id END, CASE WHEN p_side = 'no' THEN created ELSE candidate.id END, take, 100, yes_cost, no_cost, match_operation, clock_timestamp());
    UPDATE app.prediction_order SET filled_quantity = filled_quantity + take, state = CASE WHEN filled_quantity + take = app.prediction_order.quantity THEN 'filled' ELSE 'open' END WHERE id = candidate.id;
    UPDATE app.prediction_order SET filled_quantity = filled_quantity + take WHERE id = created;
    PERFORM app.refresh_prediction_hold(candidate.id);
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = match_operation;
    needed := needed - take;
  END LOOP;
  IF needed = 0 THEN UPDATE app.prediction_order SET state = 'filled' WHERE id = created; END IF;
  PERFORM app.refresh_prediction_hold(created);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', created));
END $$;

CREATE OR REPLACE FUNCTION app.my_account_trade_restricted() RETURNS boolean
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
BEGIN
  IF actor IS NULL THEN
    RETURN false;
  END IF;
  RETURN app.account_trade_restricted(actor);
END $$;

REVOKE ALL ON FUNCTION app.my_account_trade_restricted() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.my_account_trade_restricted() TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_account()
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SET search_path TO ''
AS $function$
DECLARE actor uuid:=app.current_account_id(); authority jsonb; result jsonb;
BEGIN
 IF actor IS NULL THEN
  authority:=app.read_current_session();
  IF authority->>'status'='fail' THEN RETURN authority; END IF;
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
 END IF;
 SELECT jsonb_build_object('accountId',a.id,'username',a.username,'state',a.state,'appearanceRevision',a.appearance_revision::text,
  'defaults',jsonb_build_object('backId',p.default_back_id,'sleeveId',p.default_sleeve_id,'diceId',p.default_dice_id,'playmatId',p.default_playmat_id),
  'wallet',(SELECT jsonb_build_object('owned',coalesce(sum(v.owned),0)::text,'held',coalesce(sum(v.held),0)::text,'available',coalesce(sum(v.available),0)::text)
   FROM app.inventory_asset i JOIN app.asset_owner o ON o.id=i.owner_id
   JOIN app.asset_definition d ON d.id=i.asset_definition_id JOIN app.asset_availability v ON v.id=i.id
   WHERE o.account_id=actor AND d.kind='coin' AND d.currency_key='coin'),
  'tradeRestricted',app.my_account_trade_restricted()) INTO result
 FROM app.account a JOIN app.profile p ON p.account_id=a.id WHERE a.id=actor;
 IF result IS NULL THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='account profile is unavailable'; END IF;
 RETURN jsonb_build_object('status','success','data',result);
END $function$;
