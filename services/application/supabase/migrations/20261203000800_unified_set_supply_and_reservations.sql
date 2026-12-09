-- Phase 1: Single Unified Supply System (`app.set_supply_pool` + `app.sealed_product`)
-- and Escrow-Gated Event Supply Reservations (`app.event_supply_reservation`).
--
-- Invariants:
-- 1. `app.asset_definition` gains a first-class `sealed_product_id` FK (eliminating
--    fragile string-matching bridges for boxes, bundles, prerelease packs, and boosters).
-- 2. `app.set_supply_pool.reserved_pack_units` tracks active event reservations directly
--    on the pool row under `FOR UPDATE`, so reserved packs immediately count as
--    off-the-shelf for both availability and Smooth V2 dynamic pricing (zero double-sell,
--    zero 30-minute call-option arbitrage).
-- 3. `app.buy_sealed_product` is the single canonical direct Supply Shop purchase RPC on
--    `app.set_supply_pool`, using fixed global lock order (`account` -> `set_supply_pool`
--    -> `inventory_asset ORDER BY id`).
-- 4. `app.event_supply_reservation` requires an active `coin_hold_id` (escrow-gated) and
--    enforces practical per-event caps (`<= 72` prize pack units, `<= 384` entry pack units),
--    plus an automatic `pg_cron` expiry sweep inside `app.enqueue_background_reconcile_wake()`.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. First-class `sealed_product_id` link on `app.asset_definition`
-- ---------------------------------------------------------------------------
ALTER TABLE app.asset_definition
  ADD COLUMN IF NOT EXISTS sealed_product_id uuid UNIQUE REFERENCES app.sealed_product(id) ON DELETE RESTRICT;

ALTER TABLE app.asset_definition
  DROP CONSTRAINT IF EXISTS asset_definition_check;

ALTER TABLE app.asset_definition
  ADD CONSTRAINT asset_definition_check CHECK (
    (kind = 'coin' AND currency_key IS NOT NULL AND printing_id IS NULL AND recipe_id IS NULL AND sealed_product_id IS NULL)
    OR (kind = 'card' AND currency_key IS NULL AND printing_id IS NOT NULL AND recipe_id IS NULL AND sealed_product_id IS NULL)
    OR (kind = 'pack' AND currency_key IS NULL AND printing_id IS NULL AND recipe_id IS NOT NULL AND sealed_product_id IS NULL)
    OR (kind = 'sealed_product' AND currency_key IS NULL AND printing_id IS NULL AND recipe_id IS NULL AND sealed_product_id IS NOT NULL)
  );

GRANT SELECT (sealed_product_id) ON app.asset_definition TO authenticated;

-- Freeze sealed_product_id alongside existing asset_definition identity fields.
CREATE OR REPLACE FUNCTION app.guard_asset_definition() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF (NEW.id, NEW.kind, NEW.currency_key, NEW.printing_id, NEW.recipe_id, NEW.sealed_product_id)
     IS DISTINCT FROM
     (OLD.id, OLD.kind, OLD.currency_key, OLD.printing_id, OLD.recipe_id, OLD.sealed_product_id) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'tradable asset identity is immutable';
  END IF;
  RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION app.ensure_sealed_product_asset(p_sealed_product_id uuid) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_asset_id uuid;
BEGIN
  IF p_sealed_product_id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'sealed_product_id is required';
  END IF;

  INSERT INTO app.asset_definition (kind, sealed_product_id)
  VALUES ('sealed_product', p_sealed_product_id)
  ON CONFLICT (sealed_product_id) DO NOTHING;

  SELECT id INTO STRICT v_asset_id
  FROM app.asset_definition
  WHERE sealed_product_id = p_sealed_product_id;

  RETURN v_asset_id;
END $$;

REVOKE ALL ON FUNCTION app.ensure_sealed_product_asset(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.ensure_sealed_product_asset(uuid) TO service_role;

-- ---------------------------------------------------------------------------
-- 2. Off-the-shelf reservation tracking on `app.set_supply_pool`
-- ---------------------------------------------------------------------------
ALTER TABLE app.set_supply_pool
  ADD COLUMN IF NOT EXISTS reserved_pack_units bigint NOT NULL DEFAULT 0;

ALTER TABLE app.set_supply_pool
  DROP CONSTRAINT IF EXISTS set_supply_pool_reserved_check;

ALTER TABLE app.set_supply_pool
  ADD CONSTRAINT set_supply_pool_reserved_check
    CHECK (reserved_pack_units >= 0 AND reserved_pack_units <= remaining_pack_units);

GRANT SELECT (reserved_pack_units) ON app.set_supply_pool TO authenticated;

-- ---------------------------------------------------------------------------
-- 3. Escrow-gated Event Supply Reservations (`app.event_supply_reservation`)
-- ---------------------------------------------------------------------------
CREATE TABLE app.event_supply_reservation (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  pool_id uuid NOT NULL REFERENCES app.set_supply_pool(id) ON DELETE RESTRICT,
  sealed_product_id uuid NOT NULL REFERENCES app.sealed_product(id) ON DELETE RESTRICT,
  event_ref uuid NOT NULL,
  owner_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  purpose text NOT NULL CHECK (purpose IN ('entry_pack', 'prize_pack')),
  quantity integer NOT NULL CHECK (quantity BETWEEN 1 AND 72),
  pack_equivalent_units bigint NOT NULL CHECK (pack_equivalent_units > 0),
  quoted_total_coins numeric(78,0) NOT NULL CHECK (quoted_total_coins > 0 AND scale(quoted_total_coins) = 0),
  coin_hold_id uuid NOT NULL REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  state text NOT NULL DEFAULT 'reserved' CHECK (state IN ('reserved', 'consumed', 'released')),
  expires_at timestamptz NOT NULL,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX event_supply_reservation_event_idx
  ON app.event_supply_reservation (event_ref, state);

CREATE INDEX event_supply_reservation_expiry_idx
  ON app.event_supply_reservation (expires_at)
  WHERE state = 'reserved';

CREATE INDEX event_supply_reservation_pool_idx
  ON app.event_supply_reservation (pool_id)
  WHERE state = 'reserved';

ALTER TABLE app.event_supply_reservation ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_supply_reservation FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_supply_reservation FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, pool_id, sealed_product_id, event_ref, owner_account_id, purpose,
  quantity, pack_equivalent_units, quoted_total_coins, state, expires_at, created_at
) ON app.event_supply_reservation TO authenticated;
GRANT SELECT ON app.event_supply_reservation TO service_role;

CREATE POLICY own_event_supply_reservation_read ON app.event_supply_reservation
  FOR SELECT TO authenticated
  USING (owner_account_id = (SELECT app.current_account_id()));

-- Guard terminal state transitions on event_supply_reservation.
CREATE OR REPLACE FUNCTION app.guard_event_supply_reservation_transition() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF OLD.state <> 'reserved'
     OR NEW.state NOT IN ('consumed', 'released')
     OR (NEW.id, NEW.pool_id, NEW.sealed_product_id, NEW.event_ref, NEW.owner_account_id,
         NEW.purpose, NEW.quantity, NEW.pack_equivalent_units, NEW.quoted_total_coins,
         NEW.coin_hold_id, NEW.expires_at, NEW.created_at)
        IS DISTINCT FROM
        (OLD.id, OLD.pool_id, OLD.sealed_product_id, OLD.event_ref, OLD.owner_account_id,
         OLD.purpose, OLD.quantity, OLD.pack_equivalent_units, OLD.quoted_total_coins,
         OLD.coin_hold_id, OLD.expires_at, OLD.created_at) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply reservation identity or terminal state cannot change';
  END IF;
  NEW.updated_at := clock_timestamp();
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.guard_event_supply_reservation_transition()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER event_supply_reservation_transition
  BEFORE UPDATE ON app.event_supply_reservation
  FOR EACH ROW EXECUTE FUNCTION app.guard_event_supply_reservation_transition();

CREATE TRIGGER event_supply_reservation_history
  BEFORE DELETE ON app.event_supply_reservation
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- ---------------------------------------------------------------------------
-- 4. Update `app.read_set_supply_shop` to reflect live reserved shelf depth
-- ---------------------------------------------------------------------------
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
          greatest(0, p.remaining_pack_units - p.reserved_pack_units)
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

-- ---------------------------------------------------------------------------
-- 5. Canonical Direct Supply Shop Purchase RPC (`app.buy_sealed_product`)
--    Fixed global lock order: account -> set_supply_pool -> inventory_asset ORDER BY id
-- ---------------------------------------------------------------------------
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
  IF p_actor IS NULL OR p_pool_id IS NULL OR p_sealed_product_id IS NULL OR p_request IS NULL
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_actor, p_pool_id, p_sealed_product_id, p_request)
     OR p_quantity IS NULL OR p_quantity < 1 OR p_quantity > 100
     OR p_max_total_coins IS NULL OR p_max_total_coins !~ '^[1-9][0-9]{0,77}$' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid sealed product purchase parameters';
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
    effective_remaining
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
      'quantity', p_quantity,
      'totalCoins', quoted_total::text,
      'remainingPackUnits', pool.remaining_pack_units - units_needed
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.buy_sealed_product(uuid, uuid, uuid, integer, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.buy_sealed_product(uuid, uuid, uuid, integer, text, uuid) TO service_role;

-- ---------------------------------------------------------------------------
-- 6. Event Supply Reservation Lifecycle Helpers (Reserve / Release / Consume / Sweep)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.reserve_set_supply_units(
  p_pool_id uuid,
  p_sealed_product_id uuid,
  p_event_ref uuid,
  p_owner_account_id uuid,
  p_purpose text,
  p_quantity integer,
  p_coin_hold_id uuid,
  p_expires_at timestamptz
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  pool app.set_supply_pool;
  sp app.sealed_product;
  hold_row app.asset_hold;
  held_coins numeric(78,0);
  committed_coins numeric(78,0);
  units_needed bigint;
  existing_event_units bigint;
  effective_remaining bigint;
  available_unlocked bigint;
  quoted_total numeric(78,0);
  res_id uuid;
BEGIN
  IF p_pool_id IS NULL OR p_sealed_product_id IS NULL OR p_event_ref IS NULL
     OR p_owner_account_id IS NULL OR p_coin_hold_id IS NULL OR p_expires_at IS NULL
     OR p_expires_at <= clock_timestamp()
     OR p_purpose NOT IN ('entry_pack', 'prize_pack')
     OR p_quantity IS NULL OR p_quantity NOT BETWEEN 1 AND 72 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reservation', 'invalid supply reservation parameters'));
  END IF;

  -- Serialize cross-pool per-event cap checks cleanly via transaction-scoped advisory lock.
  PERFORM pg_advisory_xact_lock(hashtextextended('event_supply_reservation:' || p_event_ref::text, 0));

  -- Lock and verify an active event_entry coin hold owned by p_owner_account_id (prevents TOCTOU & zero-cost griefing).
  SELECT h.* INTO hold_row
  FROM app.asset_hold h
  JOIN app.asset_owner o ON o.id = h.owner_id
  WHERE h.id = p_coin_hold_id
    AND o.account_id = p_owner_account_id
    AND h.purpose = 'event_entry'
    AND h.state = 'held'
  FOR NO KEY UPDATE OF h;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('hold', 'active event coin escrow hold is required to reserve supply stock'));
  END IF;

  SELECT coalesce(sum(hl.quantity), 0) INTO held_coins
  FROM app.hold_line hl
  JOIN app.inventory_asset ia ON ia.id = hl.inventory_asset_id
  JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
  WHERE hl.hold_id = p_coin_hold_id
    AND ad.kind = 'coin'
    AND ad.currency_key = 'coin';

  SELECT coalesce(sum(r.quoted_total_coins), 0) INTO committed_coins
  FROM app.event_supply_reservation r
  WHERE r.coin_hold_id = p_coin_hold_id
    AND r.state IN ('reserved', 'consumed');

  SELECT * INTO pool FROM app.set_supply_pool WHERE id = p_pool_id FOR UPDATE;
  IF NOT FOUND OR pool.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pool', 'supply pool unavailable'));
  END IF;

  SELECT * INTO sp FROM app.sealed_product WHERE id = p_sealed_product_id AND active;
  IF NOT FOUND OR upper(sp.set_code) <> upper(pool.set_code) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('product', 'sealed product unavailable in this supply pool'));
  END IF;

  units_needed := sp.pack_equivalent_units::bigint * p_quantity::bigint;

  -- Practical per-event caps: <= 72 prize pack units (2 boxes), <= 384 entry pack units (64p * 6 packs).
  SELECT coalesce(sum(pack_equivalent_units), 0) INTO existing_event_units
  FROM app.event_supply_reservation
  WHERE event_ref = p_event_ref
    AND purpose = p_purpose
    AND state IN ('reserved', 'consumed');

  IF (p_purpose = 'prize_pack' AND existing_event_units + units_needed > 72)
     OR (p_purpose = 'entry_pack' AND existing_event_units + units_needed > 384) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('limit', 'exceeds practical per-event supply reservation cap'));
  END IF;

  effective_remaining := pool.remaining_pack_units - pool.reserved_pack_units;
  available_unlocked := least(pool.remaining_pack_units, pool.unlocked_pack_units) - pool.reserved_pack_units;

  IF units_needed > available_unlocked OR units_needed > 1000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock available'));
  END IF;

  quoted_total := app.quote_set_pool_sku_coins(
    sp.base_price_coins,
    sp.pack_equivalent_units,
    p_quantity,
    pool.starting_pack_units,
    effective_remaining
  );
  IF quoted_total IS NULL OR quoted_total <= 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('quote', 'unable to quote supply reservation'));
  END IF;

  IF held_coins < committed_coins + quoted_total THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('hold', 'coin escrow hold is insufficient to cover quoted supply reservation'));
  END IF;

  -- Immediately take reserved units off the shelf for Smooth V2 pricing & availability.
  UPDATE app.set_supply_pool
  SET reserved_pack_units = reserved_pack_units + units_needed,
      updated_at = clock_timestamp()
  WHERE id = p_pool_id;

  INSERT INTO app.event_supply_reservation (
    pool_id, sealed_product_id, event_ref, owner_account_id, purpose,
    quantity, pack_equivalent_units, quoted_total_coins, coin_hold_id, state, expires_at
  ) VALUES (
    p_pool_id, p_sealed_product_id, p_event_ref, p_owner_account_id, p_purpose,
    p_quantity, units_needed, quoted_total, p_coin_hold_id, 'reserved', p_expires_at
  ) RETURNING id INTO res_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'reservationId', res_id,
      'packEquivalentUnits', units_needed,
      'quotedTotalCoins', quoted_total::text
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.release_event_supply_reservations(
  p_event_ref uuid,
  p_owner_account_id uuid DEFAULT NULL
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_pool_id uuid;
  released_count integer := 0;
  row_cnt integer;
  actual_units bigint;
BEGIN
  IF p_event_ref IS NULL THEN
    RETURN 0;
  END IF;

  -- Lock pools strictly ordered by pool_id, then compute exact transitioned units inside CTE.
  FOR v_pool_id IN
    SELECT DISTINCT pool_id
    FROM app.event_supply_reservation
    WHERE event_ref = p_event_ref
      AND state = 'reserved'
      AND (p_owner_account_id IS NULL OR owner_account_id = p_owner_account_id)
    ORDER BY pool_id ASC
  LOOP
    PERFORM id FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;

    WITH transitioned AS (
      UPDATE app.event_supply_reservation
      SET state = 'released'
      WHERE event_ref = p_event_ref
        AND pool_id = v_pool_id
        AND state = 'reserved'
        AND (p_owner_account_id IS NULL OR owner_account_id = p_owner_account_id)
      RETURNING pack_equivalent_units
    )
    SELECT count(*)::integer, coalesce(sum(pack_equivalent_units), 0)::bigint
    INTO row_cnt, actual_units
    FROM transitioned;

    IF row_cnt > 0 THEN
      UPDATE app.set_supply_pool
      SET reserved_pack_units = reserved_pack_units - actual_units,
          updated_at = clock_timestamp()
      WHERE id = v_pool_id;
      released_count := released_count + row_cnt;
    END IF;
  END LOOP;

  RETURN released_count;
END $$;

CREATE OR REPLACE FUNCTION app.consume_event_supply_reservations(p_event_ref uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_pool_id uuid;
  consumed_count integer := 0;
  row_cnt integer;
  actual_units bigint;
BEGIN
  IF p_event_ref IS NULL THEN
    RETURN 0;
  END IF;

  -- Lock pools strictly ordered by pool_id, then compute exact transitioned units inside CTE.
  FOR v_pool_id IN
    SELECT DISTINCT pool_id
    FROM app.event_supply_reservation
    WHERE event_ref = p_event_ref
      AND state = 'reserved'
    ORDER BY pool_id ASC
  LOOP
    PERFORM id FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;

    WITH transitioned AS (
      UPDATE app.event_supply_reservation
      SET state = 'consumed'
      WHERE event_ref = p_event_ref
        AND pool_id = v_pool_id
        AND state = 'reserved'
      RETURNING pack_equivalent_units
    )
    SELECT count(*)::integer, coalesce(sum(pack_equivalent_units), 0)::bigint
    INTO row_cnt, actual_units
    FROM transitioned;

    IF row_cnt > 0 THEN
      UPDATE app.set_supply_pool
      SET reserved_pack_units = reserved_pack_units - actual_units,
          remaining_pack_units = remaining_pack_units - actual_units,
          unlocked_pack_units = greatest(0, unlocked_pack_units - actual_units),
          state = CASE WHEN remaining_pack_units - actual_units = 0 THEN 'exhausted' ELSE state END,
          updated_at = clock_timestamp()
      WHERE id = v_pool_id;
      consumed_count := consumed_count + row_cnt;
    END IF;
  END LOOP;

  RETURN consumed_count;
END $$;

CREATE OR REPLACE FUNCTION app.sweep_expired_supply_reservations() RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_pool_id uuid;
  total_released integer := 0;
  row_cnt integer;
  actual_units bigint;
BEGIN
  -- Sweep only strictly expired rows per pool under FOR UPDATE (never touches non-expired rows).
  FOR v_pool_id IN
    SELECT DISTINCT pool_id
    FROM app.event_supply_reservation
    WHERE state = 'reserved'
      AND expires_at <= clock_timestamp()
    ORDER BY pool_id ASC
  LOOP
    PERFORM id FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;

    WITH transitioned AS (
      UPDATE app.event_supply_reservation
      SET state = 'released'
      WHERE pool_id = v_pool_id
        AND state = 'reserved'
        AND expires_at <= clock_timestamp()
      RETURNING pack_equivalent_units
    )
    SELECT count(*)::integer, coalesce(sum(pack_equivalent_units), 0)::bigint
    INTO row_cnt, actual_units
    FROM transitioned;

    IF row_cnt > 0 THEN
      UPDATE app.set_supply_pool
      SET reserved_pack_units = reserved_pack_units - actual_units,
          updated_at = clock_timestamp()
      WHERE id = v_pool_id;
      total_released := total_released + row_cnt;
    END IF;
  END LOOP;

  RETURN total_released;
END $$;

REVOKE ALL ON FUNCTION
  app.reserve_set_supply_units(uuid, uuid, uuid, uuid, text, integer, uuid, timestamptz),
  app.release_event_supply_reservations(uuid, uuid),
  app.consume_event_supply_reservations(uuid),
  app.sweep_expired_supply_reservations()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 7. Wire expired reservation sweep into the 30-second Postgres reconciler cron
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.enqueue_background_reconcile_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  due_domains text[] := ARRAY[]::text[];
  secret_value text;
BEGIN
  -- Run pure-Postgres maintenance directly inside Postgres (zero external wake).
  PERFORM app.sweep_prediction_maintenance(50);
  PERFORM app.sweep_collection_event_lifecycle(120);
  PERFORM app.sweep_expired_supply_reservations();

  IF jsonb_array_length(app.read_stripe_work('purchase', NULL, 1, 'spellwake-payment-evidence')) > 0
     OR jsonb_array_length(app.read_stripe_work('event', NULL, 1, 'spellwake-payment-evidence')) > 0
     OR jsonb_array_length(app.read_stripe_work('evidence', NULL, 1, 'spellwake-payment-evidence')) > 0 THEN
    due_domains := array_append(due_domains, 'stripe');
  END IF;

  IF jsonb_array_length(app.read_patreon_work('evidence', NULL, 1, 'spellwake-patreon-evidence')) > 0 THEN
    due_domains := array_append(due_domains, 'patreon');
  END IF;

  IF jsonb_array_length(COALESCE(app.read_deletion_account_page(NULL, 1)->'items', '[]'::jsonb)) > 0 THEN
    due_domains := array_append(due_domains, 'deletion');
  END IF;

  IF cardinality(due_domains) = 0 THEN
    RETURN NULL;
  END IF;

  SELECT decrypted_secret INTO secret_value
  FROM vault.decrypted_secrets
  WHERE name = 'spellwake_reconcile_secret'
  LIMIT 1;

  IF secret_value IS NULL OR length(secret_value) < 32 THEN
    RETURN NULL;
  END IF;

  RETURN net.http_post(
    url := 'https://spellwake-api.fly.dev/v1/internal/reconcile',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := jsonb_build_object('domains', to_jsonb(due_domains)),
    timeout_milliseconds := 25000
  );
END $$;

REVOKE ALL ON FUNCTION app.enqueue_background_reconcile_wake()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
