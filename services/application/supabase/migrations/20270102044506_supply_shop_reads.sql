BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
-- Both the legacy read and the write-through POST use this single snapshot.
-- Only qualified public SKU fields are materialized, never bearer data.
CREATE FUNCTION app.supply_shop_rows(p_code text)
RETURNS TABLE(pool_id uuid, created_at timestamptz, set_code text, inputs jsonb, products jsonb, dirty boolean, pool jsonb)
LANGUAGE sql STABLE SET search_path = '' AS $$
  WITH active AS MATERIALIZED (
    SELECT p.*, greatest(0, least(p.remaining_pack_units, p.unlocked_pack_units) - p.reserved_pack_units) AS available,
      app.effective_pool_pricing_remaining(p.starting_pack_units,p.remaining_pack_units,p.reserved_pack_units,
        p.priced_remaining_pack_units,p.price_epoch_started_at,statement_timestamp()) AS pricing
    FROM app.set_supply_pool p WHERE p.state='active' AND (p_code IS NULL OR upper(p.set_code)=p_code)
  ), stamped AS MATERIALIZED (
    SELECT a.*, jsonb_build_array((SELECT sum(generation) FROM app.read_generation WHERE scope='shop'),
      a.set_code,a.available,a.pricing,a.starting_pack_units,a.normal_pack_units,a.relative_supply_ratio_bps) AS stamp
    FROM active a
  )
  SELECT a.id,a.created_at,a.set_code,a.stamp,
    coalesce(c.products, (
      SELECT jsonb_agg(jsonb_build_object(
        'id',sp.id,'skuKey',sp.sku_key,'title',sp.title,'productLine',sp.product_line,
        'physicalModelKind',sp.physical_model_kind,'msrpUsdCents',sp.msrp_usd_cents,
        'basePriceCoins',sp.base_price_coins::text,'packEquivalentUnits',sp.pack_equivalent_units,
        'availableQuantity',floor(a.available::numeric / sp.pack_equivalent_units),
        'unitQuoteCoins',app.quote_set_pool_sku_coins(sp.base_price_coins,sp.pack_equivalent_units,1,
          a.starting_pack_units,a.pricing,a.normal_pack_units,a.relative_supply_ratio_bps)::text
      ) ORDER BY sp.pack_equivalent_units,sp.sku_key)
      FROM app.sealed_product sp WHERE upper(sp.set_code)=upper(a.set_code)
        AND sp.active AND app.sealed_opening_kind(sp) IS NOT NULL
    ), '[]'::jsonb), c.pool_id IS NULL,
    jsonb_build_object('poolId',a.id,'setCode',a.set_code,'origin',a.origin,
      'startingPackUnits',a.starting_pack_units,'remainingPackUnits',a.remaining_pack_units,
      'reservedPackUnits',a.reserved_pack_units,'unlockedPackUnits',a.unlocked_pack_units,
      'relativeSupplyRatioBps',a.relative_supply_ratio_bps)
  FROM stamped a LEFT JOIN app.supply_product_projection c ON c.pool_id=a.id AND c.inputs=a.stamp
$$;
REVOKE ALL ON FUNCTION app.supply_shop_rows(text) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_set_supply_shop(p_set_code text DEFAULT NULL)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF app.current_account_id() IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  RETURN (SELECT jsonb_build_object('status','success','data',jsonb_build_object('pools',
    coalesce(jsonb_agg(pool || jsonb_build_object('products',products) ORDER BY created_at DESC,set_code),'[]')))
    FROM app.supply_shop_rows(nullif(upper(btrim(p_set_code)),'')));
END $$;

-- Keep the original RPC read-only (including GET and read-only transactions).
-- Only one refresh can write projections. Other transactions never block on
-- a projection row. A racing catalogue edit invalidates the snapshot's stamp.
CREATE FUNCTION app.read_my_supply_shop(p_set_code text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE result jsonb;
BEGIN
  IF app.current_account_id() IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  IF NOT pg_try_advisory_xact_lock(19732558, 1) THEN
    RETURN app.read_set_supply_shop(p_set_code);
  END IF;
  WITH rows AS MATERIALIZED (
    SELECT * FROM app.supply_shop_rows(nullif(upper(btrim(p_set_code)),''))
  ), refreshed AS (
    INSERT INTO app.supply_product_projection(pool_id,inputs,products)
      SELECT pool_id,inputs,products FROM rows WHERE dirty
    ON CONFLICT(pool_id) DO UPDATE SET inputs=excluded.inputs,products=excluded.products
  )
  SELECT jsonb_build_object('status','success','data',jsonb_build_object('pools',
    coalesce(jsonb_agg(pool || jsonb_build_object('products',products) ORDER BY created_at DESC,set_code),'[]')))
    INTO result FROM rows;
  RETURN result;
END $$;
REVOKE ALL ON FUNCTION app.read_my_supply_shop(text) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_supply_shop(text) TO authenticated;

-- The latest elapsed price boundary advances even without a write. One
-- backwards index seek covers all pools. Stock writes and removals also
-- advance the generation, so returning to an earlier boundary cannot replay
-- an old response. Never scan or re-quote products on a cache hit.
CREATE FUNCTION app.read_my_shop_version()
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  stamp jsonb;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  SELECT jsonb_build_array(
    (SELECT sum(generation) FROM app.read_generation WHERE scope IN ('shop','stock')),
    (SELECT price_epoch_started_at FROM app.set_supply_pool
     WHERE state='active' AND price_epoch_started_at <= statement_timestamp() - interval '5 minutes'
     ORDER BY price_epoch_started_at DESC LIMIT 1))
  INTO stamp;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','version',encode(sha256(convert_to(stamp::text,'UTF8')),'hex'),
    'shared',true,'projection',NULL));
END $$;
REVOKE ALL ON FUNCTION app.read_my_shop_version() FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_shop_version() TO authenticated;
COMMIT;
