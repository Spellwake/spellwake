-- Throttle sealed-product supply price changes to 5-minute epochs with a 5% volume
-- circuit breaker on `app.set_supply_pool`.
--
-- Behavior:
-- - Each active pool snapshots `priced_remaining_pack_units` and `price_epoch_started_at`.
-- - Within a 5-minute window, quotes and purchases price from `priced_remaining_pack_units`
--   so concurrent buyers do not fail with "price changed" on every single pack sold.
-- - If 5 minutes elapse OR effective remaining supply shifts by >= 5% of `starting_pack_units`
--   (circuit breaker, minimum 1 pack-unit) OR live supply increases above the snapshot (e.g.,
--   an event reservation expires/cancels), the effective pricing basis snaps to live remaining
--   supply immediately and starts a new 5-minute epoch on the next purchase.

BEGIN;

ALTER TABLE app.set_supply_pool
  ADD COLUMN IF NOT EXISTS priced_remaining_pack_units bigint,
  ADD COLUMN IF NOT EXISTS price_epoch_started_at timestamptz NOT NULL DEFAULT clock_timestamp();

UPDATE app.set_supply_pool
SET priced_remaining_pack_units = greatest(0, remaining_pack_units - reserved_pack_units),
    price_epoch_started_at = coalesce(updated_at, created_at, clock_timestamp())
WHERE priced_remaining_pack_units IS NULL;

ALTER TABLE app.set_supply_pool
  DROP CONSTRAINT IF EXISTS set_supply_pool_priced_remaining_check;

ALTER TABLE app.set_supply_pool
  ADD CONSTRAINT set_supply_pool_priced_remaining_check
  CHECK (
    priced_remaining_pack_units IS NULL
    OR (priced_remaining_pack_units >= 0 AND priced_remaining_pack_units <= starting_pack_units)
  );

GRANT SELECT (priced_remaining_pack_units, price_epoch_started_at)
  ON app.set_supply_pool TO authenticated;

-- Single source of truth for the pool's effective remaining pack-units used for pricing.
-- Returns live remaining supply when:
--   1. No snapshot exists yet,
--   2. At least 5 minutes have elapsed since `p_price_epoch_started_at`,
--   3. Live remaining supply rose above the snapshot (e.g. reservation released/expired), or
--   4. Live remaining supply dropped by >= 5% of `p_starting_pack_units` (min 1 unit).
CREATE OR REPLACE FUNCTION app.effective_pool_pricing_remaining(
  p_starting_pack_units bigint,
  p_remaining_pack_units bigint,
  p_reserved_pack_units bigint,
  p_priced_remaining_pack_units bigint,
  p_price_epoch_started_at timestamptz,
  p_now timestamptz DEFAULT clock_timestamp()
) RETURNS bigint
LANGUAGE plpgsql STABLE SET search_path TO '' AS $function$
DECLARE
  live_remaining bigint := greatest(0, coalesce(p_remaining_pack_units, 0) - coalesce(p_reserved_pack_units, 0));
  breaker_units bigint := greatest(1::bigint, ceil(coalesce(p_starting_pack_units, 1)::numeric * 0.05)::bigint);
BEGIN
  IF p_priced_remaining_pack_units IS NULL
    OR p_price_epoch_started_at IS NULL
    OR (p_now - p_price_epoch_started_at) >= interval '5 minutes'
    OR live_remaining > p_priced_remaining_pack_units
    OR (p_priced_remaining_pack_units - live_remaining) >= breaker_units
  THEN
    RETURN live_remaining;
  END IF;

  RETURN least(coalesce(p_starting_pack_units, live_remaining), greatest(0, p_priced_remaining_pack_units));
END $function$;

REVOKE ALL ON FUNCTION app.effective_pool_pricing_remaining(bigint, bigint, bigint, bigint, timestamptz, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.effective_pool_pricing_remaining(bigint, bigint, bigint, bigint, timestamptz, timestamptz)
  TO authenticated, service_role;

-- Initialize pricing snapshot when publishing a new set supply pool.
CREATE OR REPLACE FUNCTION app.publish_set_supply_pool(
  p_set_code text,
  p_starting_pack_units bigint,
  p_normal_pack_units bigint,
  p_ratio_bps integer,
  p_unlocked_pack_units bigint,
  p_origin text,
  p_release_ref text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path TO '' AS $function$
DECLARE
  norm_set text := upper(btrim(coalesce(p_set_code, '')));
  sku_count integer;
  pool_id uuid;
  v_now timestamptz := clock_timestamp();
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
    normal_pack_units, relative_supply_ratio_bps, unlocked_pack_units, state,
    priced_remaining_pack_units, price_epoch_started_at
  ) VALUES (
    norm_set, p_origin, p_release_ref, p_starting_pack_units, p_starting_pack_units,
    p_normal_pack_units, coalesce(p_ratio_bps, 10000), p_unlocked_pack_units, 'active',
    p_starting_pack_units, v_now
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
END $function$;

-- Use throttled pricing basis in shop overview reads.
CREATE OR REPLACE FUNCTION app.read_set_supply_shop(p_set_code text DEFAULT NULL::text)
RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path TO '' AS $function$
DECLARE
  actor uuid := app.current_account_id();
  norm_set text := nullif(upper(btrim(coalesce(p_set_code, ''))), '');
  pools jsonb;
  v_now timestamptz := clock_timestamp();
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
          app.effective_pool_pricing_remaining(
            p.starting_pack_units,
            p.remaining_pack_units,
            p.reserved_pack_units,
            p.priced_remaining_pack_units,
            p.price_epoch_started_at,
            v_now
          ),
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
END $function$;

-- Use throttled pricing basis in multi-unit quote reads.
CREATE OR REPLACE FUNCTION app.read_sealed_product_quote(
  p_pool_id uuid,
  p_sealed_product_id uuid,
  p_quantity integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  pool app.set_supply_pool;
  sp app.sealed_product;
  units_needed bigint;
  effective_remaining bigint;
  pricing_remaining bigint;
  available_unlocked bigint;
  available_qty bigint;
  quarter_remaining bigint;
  quoted_total numeric(78, 0);
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_quantity IS NULL OR p_quantity <= 0 OR p_quantity > 1000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('quantity', 'quantity must be between 1 and 1000'));
  END IF;

  SELECT * INTO pool FROM app.set_supply_pool WHERE id = p_pool_id;
  IF NOT FOUND OR pool.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pool', 'supply pool unavailable'));
  END IF;

  SELECT * INTO sp FROM app.sealed_product WHERE id = p_sealed_product_id AND active;
  IF NOT FOUND OR upper(sp.set_code) <> upper(pool.set_code) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('product', 'sealed product unavailable in this supply pool'));
  END IF;

  effective_remaining := greatest(0, pool.remaining_pack_units - pool.reserved_pack_units);
  available_unlocked := greatest(0, least(pool.remaining_pack_units, pool.unlocked_pack_units) - pool.reserved_pack_units);
  available_qty := floor(available_unlocked::numeric / sp.pack_equivalent_units::numeric)::bigint;
  quarter_remaining := floor(effective_remaining::numeric / sp.pack_equivalent_units::numeric)::bigint;
  units_needed := sp.pack_equivalent_units::bigint * p_quantity::bigint;
  pricing_remaining := app.effective_pool_pricing_remaining(
    pool.starting_pack_units,
    pool.remaining_pack_units,
    pool.reserved_pack_units,
    pool.priced_remaining_pack_units,
    pool.price_epoch_started_at,
    clock_timestamp()
  );

  IF units_needed <= available_unlocked AND units_needed <= 1000 THEN
    quoted_total := app.quote_set_pool_sku_coins(
      sp.base_price_coins,
      sp.pack_equivalent_units,
      p_quantity,
      pool.starting_pack_units,
      pricing_remaining,
      pool.normal_pack_units
    );
  ELSE
    quoted_total := NULL;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'quote', jsonb_build_object(
        'poolId', pool.id,
        'sealedProductId', sp.id,
        'quantity', p_quantity::text,
        'remaining', quarter_remaining::text,
        'availableNow', available_qty::text,
        'total', CASE WHEN quoted_total IS NOT NULL THEN quoted_total::text ELSE NULL END,
        'policyId', pool.id,
        'revision', '0'
      )
    )
  );
END $$;

-- Use throttled pricing basis in purchases, persisting new 5-minute epochs on expiry
-- or immediately when cumulative sales in the current epoch hit the 5% circuit breaker.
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
  pricing_remaining bigint;
  available_unlocked bigint;
  quoted_total numeric(78,0);
  owner_id uuid;
  coin_def uuid;
  prod_def uuid;
  coin_inv uuid;
  prod_inv uuid;
  op_id uuid;
  v_now timestamptz := clock_timestamp();
  breaker_units bigint;
  epoch_reset_before boolean;
  new_live_remaining bigint;
  next_priced_remaining bigint;
  next_epoch_started_at timestamptz;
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

  pricing_remaining := app.effective_pool_pricing_remaining(
    pool.starting_pack_units,
    pool.remaining_pack_units,
    pool.reserved_pack_units,
    pool.priced_remaining_pack_units,
    pool.price_epoch_started_at,
    v_now
  );

  quoted_total := app.quote_set_pool_sku_coins(
    sp.base_price_coins,
    sp.pack_equivalent_units,
    p_quantity,
    pool.starting_pack_units,
    pricing_remaining,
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
  VALUES ('supply_purchase', receipt.id::text, 'sealed_product_purchase_v1', p_actor, v_now, 'pending')
  RETURNING id INTO op_id;

  INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (op_id, coin_inv, 'debit', quoted_total, 'supply_purchase', p_pool_id::text),
    (op_id, prod_inv, 'credit', p_quantity, 'supply_purchase', p_pool_id::text);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = op_id;
  UPDATE app.command_receipt SET operation_id = op_id WHERE id = receipt.id;

  breaker_units := greatest(1::bigint, ceil(pool.starting_pack_units::numeric * 0.05)::bigint);
  epoch_reset_before :=
    pool.priced_remaining_pack_units IS NULL
    OR pool.price_epoch_started_at IS NULL
    OR (v_now - pool.price_epoch_started_at) >= interval '5 minutes'
    OR pool.priced_remaining_pack_units <> pricing_remaining;
  new_live_remaining := greatest(0, (pool.remaining_pack_units - units_needed) - pool.reserved_pack_units);

  IF (pricing_remaining - new_live_remaining) >= breaker_units THEN
    -- Circuit breaker tripped: immediately snap pricing to post-purchase remaining supply
    -- and start a fresh 5-minute epoch.
    next_priced_remaining := new_live_remaining;
    next_epoch_started_at := v_now;
  ELSIF epoch_reset_before THEN
    -- A new 5-minute epoch started on this purchase; hold the epoch-start snapshot for
    -- concurrent buyers during the next 5 minutes.
    next_priced_remaining := pricing_remaining;
    next_epoch_started_at := v_now;
  ELSE
    next_priced_remaining := pool.priced_remaining_pack_units;
    next_epoch_started_at := pool.price_epoch_started_at;
  END IF;

  UPDATE app.set_supply_pool
  SET remaining_pack_units = remaining_pack_units - units_needed,
      unlocked_pack_units = greatest(0, unlocked_pack_units - units_needed),
      priced_remaining_pack_units = next_priced_remaining,
      price_epoch_started_at = next_epoch_started_at,
      state = CASE WHEN remaining_pack_units - units_needed = 0 THEN 'exhausted' ELSE state END,
      updated_at = v_now
  WHERE id = p_pool_id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'operationId', op_id::text,
      'poolId', p_pool_id::text,
      'sealedProductId', sp.id::text,
      'quantity', p_quantity::text,
      'totalCoins', quoted_total::text,
      'remainingPackUnits', (pool.remaining_pack_units - units_needed)::text
    )
  );
END $function$;

COMMIT;
