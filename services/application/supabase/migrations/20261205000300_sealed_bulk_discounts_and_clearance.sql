-- ---------------------------------------------------------------------------
-- Sealed Product Bulk Discounts & Bounded Clearance Pricing Parity
--
-- 1. Aligns `app.quote_set_pool_sku_coins` with `policy::PricingWindow` and
--    `app.window_unit_price` by applying bounded scarcity / clearance scaling
--    `max(3/5, normal_pack_units / starting_pack_units)` when `p_normal_units`
--    is supplied (defaulting to `p_starting_units` for backward compatibility).
-- 2. Updates `app.read_set_supply_shop` and `app.buy_sealed_product` to pass
--    `set_supply_pool.normal_pack_units` into `app.quote_set_pool_sku_coins`.
-- 3. Applies canonical bulk discounts to multi-pack containers in
--    `app.sealed_product` relative to constituent single-pack base value:
--      - `booster_box`: 10% bulk discount (e.g. 36-pack 32,400, 30-pack 27,000,
--        12-pack Collector 54,000).
--      - `bundle` / `gift_bundle`: drops the legacy +1,000 coin basic-land
--        surcharge and applies a 5% bulk discount (e.g. 9-pack Bundle 8,550,
--        Gift Bundle 13,300), making the 40 set/foil basic lands a true bonus.
-- ---------------------------------------------------------------------------

-- 1. Update `app.quote_set_pool_sku_coins` with optional `p_normal_units`
DROP FUNCTION IF EXISTS app.quote_set_pool_sku_coins(numeric, integer, integer, bigint, bigint);

CREATE OR REPLACE FUNCTION app.quote_set_pool_sku_coins(
  p_base_price_coins numeric,
  p_pack_equivalent_units integer,
  p_quantity integer,
  p_starting_units bigint,
  p_remaining_units bigint,
  p_normal_units bigint DEFAULT NULL
) RETURNS numeric
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  units_needed bigint := p_pack_equivalent_units::bigint * p_quantity::bigint;
  w numeric := p_starting_units::numeric;
  n numeric := coalesce(p_normal_units, p_starting_units)::numeric;
  scarcity_num numeric;
  scarcity_den numeric;
  r numeric;
  m_num numeric;
  m_den numeric;
  step_num numeric;
  step_den numeric;
  total_coins numeric := 0;
  i bigint;
BEGIN
  IF p_base_price_coins IS NULL OR p_pack_equivalent_units IS NULL
    OR p_quantity IS NULL OR p_starting_units IS NULL OR p_remaining_units IS NULL
    OR p_base_price_coins <= 0 OR p_pack_equivalent_units <= 0 OR p_quantity <= 0
    OR p_starting_units <= 0 OR n <= 0 OR p_remaining_units < units_needed OR units_needed > 1000
  THEN
    RETURN NULL;
  END IF;

  -- Bounded scarcity / clearance factor: max(3/5, N / W)
  IF n * 5 < w * 3 THEN
    scarcity_num := 3;
    scarcity_den := 5;
  ELSE
    scarcity_num := n;
    scarcity_den := w;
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
    step_num := p_base_price_coins * m_num * scarcity_num;
    step_den := p_pack_equivalent_units::numeric * m_den * scarcity_den;
    total_coins := total_coins + ceil(step_num / step_den);
  END LOOP;

  RETURN total_coins;
END $$;

-- 2. Pass `normal_pack_units` from `app.read_set_supply_shop`
CREATE OR REPLACE FUNCTION app.read_set_supply_shop(p_set_code text DEFAULT NULL) RETURNS jsonb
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
    'reservedPackUnits', p.reserved_pack_units,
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
        'availableQuantity', floor(
          greatest(0, least(p.remaining_pack_units, p.unlocked_pack_units) - p.reserved_pack_units)::numeric
          / sp.pack_equivalent_units::numeric
        ),
        'unitQuoteCoins', app.quote_set_pool_sku_coins(
          sp.base_price_coins,
          sp.pack_equivalent_units,
          1,
          p.starting_pack_units,
          greatest(0, p.remaining_pack_units - p.reserved_pack_units),
          p.normal_pack_units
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

-- 3. Pass `normal_pack_units` from `app.buy_sealed_product`
CREATE OR REPLACE FUNCTION app.buy_sealed_product(
  p_actor uuid,
  p_pool_id uuid,
  p_sealed_product_id uuid,
  p_quantity integer,
  p_max_total_coins text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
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
      'operationId', op_id,
      'assetDefinitionId', prod_def,
      'skuKey', sp.sku_key,
      'quantity', p_quantity,
      'totalCoins', quoted_total::text,
      'unitsDeducted', units_needed,
      'remainingPackUnits', pool.remaining_pack_units - units_needed
    )
  );
END $$;

-- 4. Reprice existing bulk containers in `app.sealed_product`
-- Booster boxes: 10% bulk discount off linear pack-equivalent base price.
UPDATE app.sealed_product
SET base_price_coins = round((base_price_coins * 90) / 100.0),
    msrp_usd_cents = round((base_price_coins * 90) / 200.0)::integer
WHERE product_line = 'booster_box';

-- Bundles (9 packs): drop legacy +1,000 surcharge on 10,000-coin standard bundles,
-- then apply 5% bulk discount (9,000 -> 8,550; 13,500 -> 12,825; 18,000 -> 17,100).
UPDATE app.sealed_product
SET base_price_coins = round(((CASE WHEN base_price_coins = 10000 THEN 9000 ELSE base_price_coins END) * 95) / 100.0),
    msrp_usd_cents = round(((CASE WHEN base_price_coins = 10000 THEN 9000 ELSE base_price_coins END) * 95) / 200.0)::integer
WHERE product_line = 'bundle';

-- Gift Bundles (9 Play + 1 Collector = 14 pack units): drop legacy +1,000 surcharge
-- (15,000 -> 14,000), then apply 5% bulk discount (14,000 -> 13,300).
UPDATE app.sealed_product
SET base_price_coins = round(((CASE WHEN base_price_coins = 15000 THEN 14000 ELSE base_price_coins END) * 95) / 100.0),
    msrp_usd_cents = round(((CASE WHEN base_price_coins = 15000 THEN 14000 ELSE base_price_coins END) * 95) / 200.0)::integer
WHERE product_line = 'gift_bundle';
