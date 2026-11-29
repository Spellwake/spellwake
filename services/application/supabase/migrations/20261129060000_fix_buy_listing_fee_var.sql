BEGIN;

-- Fix unqualified PL/pgSQL block-label references (`buy_listing.fee_coins` and
-- `buy_listing_partial.fee_coins`) introduced in 20261128042000_collection_macro_hardening.sql.
-- Using a distinct local variable name (`v_fee_coins`) avoids column/variable ambiguity
-- without requiring a block label and fixes 42P01 errors on marketplace purchases.

CREATE OR REPLACE FUNCTION app.buy_listing(p_actor uuid, p_listing uuid, p_revision text, p_price text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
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
  IF buyer_restricted THEN
    restriction_error := app.check_restricted_market_buy(p_actor, listing.asset_definition_id, unit_price, listing.total_price_coins, true);
    IF restriction_error IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
    END IF;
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
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_listing, 'feeCoins', v_fee_coins::text));
END $$;

REVOKE ALL ON FUNCTION app.buy_listing(uuid, uuid, text, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.buy_listing(uuid, uuid, text, text, uuid) TO service_role;

CREATE OR REPLACE FUNCTION app.buy_listing_partial(p_actor uuid, p_listing uuid, p_quantity text, p_revision text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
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
  IF buyer_restricted THEN
    restriction_error := app.check_restricted_market_buy(p_actor, listing.asset_definition_id, unit_price, order_total, true);
    IF restriction_error IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
    END IF;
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
END $$;

REVOKE ALL ON FUNCTION app.buy_listing_partial(uuid, uuid, text, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.buy_listing_partial(uuid, uuid, text, text, uuid) TO service_role;

COMMIT;
