-- Authenticated multi-unit quote RPC for sealed products in a shared set supply pool.
BEGIN;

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

  IF units_needed <= available_unlocked AND units_needed <= 1000 THEN
    quoted_total := app.quote_set_pool_sku_coins(
      sp.base_price_coins,
      sp.pack_equivalent_units,
      p_quantity,
      pool.starting_pack_units,
      effective_remaining,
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

REVOKE ALL ON FUNCTION app.read_sealed_product_quote(uuid, uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_sealed_product_quote(uuid, uuid, integer) TO authenticated;

COMMIT;
