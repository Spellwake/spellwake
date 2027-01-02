BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE FUNCTION app.sealed_opening_kind(sp app.sealed_product, ancestors uuid[] DEFAULT '{}'::uuid[])
 RETURNS text
 LANGUAGE plpgsql
 STABLE
 SET search_path = ''
AS $$
DECLARE
  child app.sealed_product;
  grants jsonb;
  qualified_keys text[];
BEGIN
  IF sp.id IS NULL OR sp.id = ANY(ancestors) OR cardinality(ancestors) >= 16 THEN
    RETURN NULL;
  END IF;
  ancestors := array_append(ancestors, sp.id);

  IF sp.authored_contents_json IS NOT NULL THEN
    IF EXISTS (
      SELECT FROM jsonb_array_elements(sp.authored_contents_json->'fixedCards') f
      LEFT JOIN app.printing p ON p.id = (f->>'printingId')::uuid
      WHERE p.id IS NULL OR coalesce(f->>'quantity', '1') !~ '^[1-9][0-9]{0,5}$'
    ) THEN RETURN NULL; END IF;
    -- Each receipt exposes a single reveal pack, capped at 400 cards.
    IF (SELECT sum(coalesce((f->>'quantity')::integer, 1))
        FROM jsonb_array_elements(sp.authored_contents_json->'fixedCards') f) > 400
      OR jsonb_array_length(sp.authored_contents_json->'sealedGrants') > 240 THEN RETURN NULL; END IF;
    grants := sp.authored_contents_json->'sealedGrants';
  ELSIF sp.is_container AND sp.pack_count > 1 AND sp.product_line IN (
    'commander_deck','precon_deck','duel_deck','starter_kit','theme_booster','secret_lair','box_set'
  ) THEN
    grants := app.resolve_set_of_n_children(sp, sp.pack_count);
    IF jsonb_array_length(grants) = 0 THEN RETURN NULL; END IF;
  ELSIF sp.product_line IN ('sealed_case','booster_box','bundle','gift_bundle','prerelease_pack')
    AND upper(sp.set_code) <> 'SLD' AND lower(sp.title) NOT LIKE '%secret lair%' THEN
    child := app.resolve_container_child_sealed_product(sp, false);
    IF app.sealed_opening_kind(child, ancestors) IS NULL THEN RETURN NULL; END IF;
    IF sp.product_line = 'gift_bundle' AND coalesce(sp.pack_count, sp.pack_equivalent_units) >= 2 THEN
      child := app.resolve_container_child_sealed_product(sp, true);
      IF child.id IS NOT NULL AND app.sealed_opening_kind(child, ancestors) IS NULL THEN RETURN NULL; END IF;
    END IF;
    RETURN 'container';
  ELSIF sp.is_container OR sp.product_line NOT IN (
    'play_booster','draft_booster','set_booster','collector_booster','jumpstart_booster',
    'theme_booster','promo_pack','tournament_pack'
  ) THEN
    RETURN NULL;
  ELSE
    IF sp.booster_config_json IS NULL THEN
      -- Only an explicit SKU link can substitute for missing native sheets.
      RETURN (SELECT 'legacy' FROM app.booster_product bp
        JOIN app.booster_recipe r ON r.product_id = bp.id
        WHERE bp.sealed_product_id = sp.id AND r.opening_plan IS NOT NULL
          AND r.opening_qualified_at IS NOT NULL AND r.qualified_at IS NOT NULL LIMIT 1);
    END IF;
    IF NOT sp.active OR length(sp.sku_key) > 96
      OR jsonb_typeof(sp.booster_config_json->'variants') IS DISTINCT FROM 'array'
      OR jsonb_array_length(sp.booster_config_json->'variants') = 0 THEN RETURN NULL; END IF;
    -- Many variants reuse the same sheets. Read their qualification once
    -- per product and validate distinct slot lists without a query per slot.
    SELECT array_agg(sheet_key) INTO qualified_keys
    FROM app.sealed_product_sheet WHERE sealed_product_id = sp.id AND entries_qualified;
    IF qualified_keys IS NULL OR EXISTS (
      SELECT FROM jsonb_array_elements(sp.booster_config_json->'variants') v
      WHERE coalesce(v->>'weight','1') !~ '^[1-9][0-9]{0,18}$'
         OR jsonb_typeof(v->'slots') IS DISTINCT FROM 'array'
         OR jsonb_array_length(v->'slots') = 0
    ) THEN RETURN NULL; END IF;
    IF EXISTS (
      SELECT FROM (
        -- Integer syntax matters to opening. JSONB equality merges 1 and 1.0.
        SELECT DISTINCT ON ((v->>'slots') COLLATE "C") v->'slots' AS slots
        FROM jsonb_array_elements(sp.booster_config_json->'variants') v
      ) variant
      CROSS JOIN LATERAL (
        SELECT sum(CASE WHEN slot->>'count' ~ '^[1-9][0-9]{0,5}$'
                          AND coalesce(slot->>'chapter','0') ~ '^[0-9]{1,9}$'
                          AND slot->>'sheetKey' = ANY(qualified_keys)
                        THEN (slot->>'count')::integer ELSE 401 END) AS cards
        FROM jsonb_array_elements(variant.slots) slot
      ) totals WHERE totals.cards > 400
    ) THEN RETURN NULL; END IF;
    RETURN 'collation';
  END IF;

  IF EXISTS (
    SELECT FROM jsonb_array_elements(grants) g
    LEFT JOIN app.sealed_product c ON c.sku_key = g->>'skuKey'
    WHERE c.id IS NULL OR coalesce(g->>'quantity','1') !~ '^[1-9][0-9]{0,5}$'
      OR app.sealed_opening_kind(c, ancestors) IS NULL
  ) THEN RETURN NULL; END IF;
  RETURN CASE WHEN sp.authored_contents_json IS NOT NULL THEN 'authored' ELSE 'set' END;
EXCEPTION WHEN invalid_text_representation OR invalid_parameter_value THEN
  RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION app.supply_shop_rows(p_code text)
 RETURNS TABLE(pool_id uuid, created_at timestamp with time zone, set_code text, inputs jsonb, products jsonb, dirty boolean, pool jsonb)
 LANGUAGE sql
 STABLE
 SET search_path = ''
AS $$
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
    CASE
      WHEN c.inputs = a.stamp THEN c.products
      -- A stock-only miss keeps the ordered, qualified catalogue. Reprice
      -- each cached SKU once without reading product or sheet rows.
      WHEN c.pool_id IS NOT NULL THEN (
        SELECT coalesce(jsonb_agg(item || jsonb_build_object(
          'availableQuantity',floor(a.available::numeric / (item->>'packEquivalentUnits')::integer),
          'unitQuoteCoins',app.quote_set_pool_sku_coins((item->>'basePriceCoins')::numeric,
            (item->>'packEquivalentUnits')::integer,1,a.starting_pack_units,a.pricing,
            a.normal_pack_units,a.relative_supply_ratio_bps)::text
        ) ORDER BY ordinal),'[]')
        FROM jsonb_array_elements(c.products) WITH ORDINALITY AS cached(item,ordinal)
      )
      ELSE coalesce((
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
      ), '[]'::jsonb)
    END, c.inputs IS DISTINCT FROM a.stamp,
    jsonb_build_object('poolId',a.id,'setCode',a.set_code,'origin',a.origin,
      'startingPackUnits',a.starting_pack_units,'remainingPackUnits',a.remaining_pack_units,
      'reservedPackUnits',a.reserved_pack_units,'unlockedPackUnits',a.unlocked_pack_units,
      'relativeSupplyRatioBps',a.relative_supply_ratio_bps)
  FROM stamped a LEFT JOIN app.supply_product_projection c ON c.pool_id=a.id
    AND c.inputs->0=a.stamp->0 AND c.inputs->1=a.stamp->1
$$;

COMMIT;
