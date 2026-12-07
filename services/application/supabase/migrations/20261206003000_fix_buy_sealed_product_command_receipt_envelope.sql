-- Fix `app.buy_sealed_product` response payload so every field in `data` is a JSON string,
-- satisfying `app.command_receipt`'s `command_response_envelope` check constraint.

BEGIN;

CREATE OR REPLACE FUNCTION app.buy_sealed_product(
  p_actor uuid,
  p_pool_id uuid,
  p_sealed_product_id uuid,
  p_quantity integer,
  p_max_total_coins text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path TO '' AS $function$
DECLARE
  receipt app.command_receipt;
  pool app.set_supply_pool;
  sp app.sealed_product;
  max_total numeric(78,0);
  units_needed bigint;
  effective_remaining bigint;
  available_unlocked bigint;
  quoted_total numeric(78,0);
  owner_id uuid;
  coin_def uuid;
  prod_def uuid;
  coin_inv uuid;
  prod_inv uuid;
  op_id uuid;
BEGIN
  IF p_quantity IS NULL OR p_quantity <= 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('quantity', 'quantity must be positive'));
  END IF;
  IF p_max_total_coins IS NULL OR p_max_total_coins !~ '^[0-9]+$' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('maxTotalCoins', 'invalid max coin amount'));
  END IF;

  max_total := p_max_total_coins::numeric;

  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'sealed_product_purchase_v1',
    p_pool_id::text || ':' || p_sealed_product_id::text,
    jsonb_build_object('quantity', p_quantity, 'maxTotalCoins', p_max_total_coins)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  -- Lock 1: Account
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  -- Lock 2: Shared set supply pool
  SELECT * INTO pool FROM app.set_supply_pool WHERE id = p_pool_id FOR UPDATE;
  IF NOT FOUND OR pool.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('pool', 'supply pool unavailable'));
  END IF;

  SELECT * INTO sp FROM app.sealed_product WHERE id = p_sealed_product_id AND active;
  IF NOT FOUND OR upper(sp.set_code) <> upper(pool.set_code) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('product', 'sealed product unavailable in this supply pool'));
  END IF;

  units_needed := sp.pack_equivalent_units::bigint * p_quantity::bigint;
  effective_remaining := pool.remaining_pack_units - pool.reserved_pack_units;
  available_unlocked := least(pool.remaining_pack_units, pool.unlocked_pack_units) - pool.reserved_pack_units;

  IF units_needed > available_unlocked OR units_needed > 1000 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('stock', 'insufficient supply stock available'));
  END IF;

  quoted_total := app.quote_set_pool_sku_coins(
    sp.base_price_coins,
    sp.pack_equivalent_units,
    p_quantity,
    pool.starting_pack_units,
    effective_remaining,
    pool.normal_pack_units
  );
  IF quoted_total IS NULL OR quoted_total <= 0 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('quote', 'unable to quote sealed product price'));
  END IF;
  IF quoted_total > max_total THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('price', format('price changed to %s coins', quoted_total::text))
    );
  END IF;

  SELECT id INTO STRICT owner_id FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  prod_def := app.ensure_sealed_product_asset(sp.id);

  coin_inv := app.ensure_inventory(owner_id, coin_def);
  prod_inv := app.ensure_inventory(owner_id, prod_def);

  -- Lock 3: Inventory rows strictly ordered by id
  PERFORM id FROM app.inventory_asset WHERE id IN (coin_inv, prod_inv) ORDER BY id FOR UPDATE;

  IF NOT app.bundle_available(owner_id, jsonb_build_array(jsonb_build_object('assetId', coin_def, 'quantity', quoted_total::text))) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins'));
  END IF;

  INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('supply_purchase', receipt.id::text, 'sealed_product_purchase_v1', p_actor, clock_timestamp(), 'pending')
  RETURNING id INTO op_id;

  INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (op_id, coin_inv, 'debit', quoted_total, 'supply_purchase', p_pool_id::text),
    (op_id, prod_inv, 'credit', p_quantity, 'supply_purchase', p_pool_id::text);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = op_id;
  UPDATE app.command_receipt SET operation_id = op_id WHERE id = receipt.id;

  UPDATE app.set_supply_pool
  SET remaining_pack_units = remaining_pack_units - units_needed,
      unlocked_pack_units = greatest(0, unlocked_pack_units - units_needed),
      state = CASE WHEN remaining_pack_units - units_needed = 0 THEN 'exhausted' ELSE state END,
      updated_at = clock_timestamp()
  WHERE id = p_pool_id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'operationId', op_id::text,
      'assetDefinitionId', prod_def::text,
      'skuKey', sp.sku_key,
      'quantity', p_quantity::text,
      'totalCoins', quoted_total::text,
      'unitsDeducted', units_needed::text,
      'remainingPackUnits', (pool.remaining_pack_units - units_needed)::text
    )
  );
END $function$;

COMMIT;
