BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- A generation is the sum of all committed increments for a scope. No writer
-- waits on a shard while holding a catalogue, owner or game lock. The initial
-- snapshot starts at zero, so installation needs no backfill.
CREATE TABLE app.read_generation (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  scope text NOT NULL,
  owner_id uuid,
  generation bigint NOT NULL
);
CREATE INDEX read_generation_scope ON app.read_generation(scope, owner_id);
ALTER TABLE app.read_generation ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.read_generation FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.read_generation FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.bump_read_generation(p_scope text, p_owner uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  UPDATE app.read_generation SET generation = generation + 1 WHERE id = (
    SELECT id FROM app.read_generation WHERE scope = p_scope
      AND (owner_id = p_owner OR (p_owner IS NULL AND owner_id IS NULL))
    LIMIT 1 FOR UPDATE SKIP LOCKED
  );
  IF NOT FOUND THEN
    INSERT INTO app.read_generation(scope, owner_id, generation) VALUES (p_scope, p_owner, 1);
  END IF;
END $$;

CREATE FUNCTION app.advance_read_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF TG_LEVEL = 'STATEMENT' THEN
    PERFORM app.bump_read_generation(TG_ARGV[0], NULL);
  ELSE
    IF TG_OP <> 'DELETE' AND NEW.account_id IS NOT NULL THEN
      PERFORM app.bump_read_generation(TG_ARGV[0], NEW.account_id);
    END IF;
    IF TG_OP <> 'INSERT' AND OLD.account_id IS NOT NULL AND
        (TG_OP = 'DELETE' OR OLD.account_id IS DISTINCT FROM NEW.account_id) THEN
      PERFORM app.bump_read_generation(TG_ARGV[0], OLD.account_id);
    END IF;
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.bump_read_generation(text,uuid), app.advance_read_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Include transitive container children, legacy links, printing references
-- and qualification changes. Pool availability and price epochs are checked
-- separately so one purchase never invalidates the rest of the catalogue.
DO $$
DECLARE source text;
BEGIN
  FOREACH source IN ARRAY ARRAY['sealed_product','sealed_product_sheet','booster_product','booster_recipe'] LOOP
    EXECUTE format('CREATE TRIGGER shop_generation AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE
      ON app.%I FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation(''shop'')', source);
  END LOOP;
END $$;
CREATE TRIGGER shop_generation AFTER INSERT OR UPDATE OF id OR DELETE OR TRUNCATE
  ON app.printing FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('shop');

CREATE TABLE app.supply_product_projection (
  pool_id uuid PRIMARY KEY,
  inputs jsonb NOT NULL,
  products jsonb NOT NULL
);
ALTER TABLE app.supply_product_projection ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.supply_product_projection FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.supply_product_projection FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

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
COMMIT;
