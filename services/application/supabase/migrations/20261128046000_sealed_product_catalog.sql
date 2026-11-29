-- Unified Magic Sealed Product Catalog supporting every authentic product line
-- (Boosters, Prerelease Packs, Booster Boxes, Bundles, Gift Bundles, Commander Precons,
-- Starter Kits, Secret Lair Drops, and Box Sets) with MTGJSON-compatible pull-rate sheets,
-- MSRP-proportional coin pricing, and shared Smooth V2 Supply Shop pack-equivalent units.
BEGIN;

CREATE TABLE app.sealed_product (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  sku_key text NOT NULL UNIQUE CHECK (sku_key ~ '^[a-z0-9][a-z0-9_-]{2,95}$'),
  set_id uuid REFERENCES app.card_set(id) ON DELETE RESTRICT,
  set_code text NOT NULL CHECK (set_code ~ '^[A-Za-z0-9]{2,16}$'),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 200),
  product_line text NOT NULL CHECK (product_line IN (
    'draft_booster',
    'play_booster',
    'set_booster',
    'collector_booster',
    'jumpstart_booster',
    'promo_pack',
    'prerelease_pack',
    'booster_box',
    'bundle',
    'gift_bundle',
    'commander_deck',
    'starter_kit',
    'secret_lair',
    'box_set'
  )),
  physical_model_kind text NOT NULL CHECK (physical_model_kind IN (
    'booster_pack',
    'prerelease_pack',
    'booster_box',
    'bundle_box',
    'commander_precon_box',
    'starter_kit_box',
    'secret_lair_sleeve',
    'collector_vault_box'
  )),
  msrp_usd_cents integer NOT NULL CHECK (msrp_usd_cents > 0),
  base_price_coins numeric(78,0) NOT NULL CHECK (base_price_coins > 0 AND scale(base_price_coins) = 0),
  pack_equivalent_units integer NOT NULL CHECK (pack_equivalent_units > 0),
  recipe_json jsonb NOT NULL CHECK (jsonb_typeof(recipe_json) = 'array' AND jsonb_array_length(recipe_json) > 0),
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX sealed_product_set_line_idx
  ON app.sealed_product (set_code, product_line)
  WHERE active;

ALTER TABLE app.sealed_product ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.sealed_product FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.sealed_product FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, sku_key, set_id, set_code, title, product_line, physical_model_kind, msrp_usd_cents, base_price_coins, pack_equivalent_units, recipe_json, active)
  ON app.sealed_product TO authenticated;
GRANT SELECT ON app.sealed_product TO service_role;

CREATE POLICY authenticated_sealed_product_read ON app.sealed_product
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- Normalized pull-rate sheets & fixed card lists referenced by sealed_product recipes.
CREATE TABLE app.sealed_product_sheet (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  sealed_product_id uuid NOT NULL REFERENCES app.sealed_product(id) ON DELETE RESTRICT,
  sheet_key text NOT NULL CHECK (length(btrim(sheet_key)) BETWEEN 1 AND 128),
  entries_json jsonb NOT NULL CHECK (jsonb_typeof(entries_json) = 'array' AND jsonb_array_length(entries_json) > 0),
  total_weight bigint NOT NULL CHECK (total_weight > 0),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (sealed_product_id, sheet_key)
);

ALTER TABLE app.sealed_product_sheet ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.sealed_product_sheet FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.sealed_product_sheet FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, sealed_product_id, sheet_key, entries_json, total_weight)
  ON app.sealed_product_sheet TO authenticated;
GRANT SELECT ON app.sealed_product_sheet TO service_role;

CREATE POLICY authenticated_sealed_sheet_read ON app.sealed_product_sheet
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- Authenticated read RPC for browsing the full Magic sealed product catalog.
CREATE FUNCTION app.read_sealed_product_catalog(p_set_code text, p_product_line text) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  norm_set text := nullif(upper(btrim(coalesce(p_set_code, ''))), '');
  norm_line text := nullif(lower(btrim(coalesce(p_product_line, ''))), '');
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', sp.id,
    'skuKey', sp.sku_key,
    'setCode', sp.set_code,
    'title', sp.title,
    'productLine', sp.product_line,
    'physicalModelKind', sp.physical_model_kind,
    'msrpUsdCents', sp.msrp_usd_cents,
    'basePriceCoins', sp.base_price_coins::text,
    'packEquivalentUnits', sp.pack_equivalent_units,
    'recipe', sp.recipe_json
  ) ORDER BY sp.set_code ASC, sp.pack_equivalent_units ASC, sp.sku_key ASC), '[]'::jsonb)
  INTO items
  FROM app.sealed_product sp
  WHERE sp.active
    AND (norm_set IS NULL OR upper(sp.set_code) = norm_set)
    AND (norm_line IS NULL OR sp.product_line = norm_line);

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('products', items));
END $$;

REVOKE ALL ON FUNCTION app.read_sealed_product_catalog(text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_sealed_product_catalog(text, text) TO authenticated;

COMMIT;
