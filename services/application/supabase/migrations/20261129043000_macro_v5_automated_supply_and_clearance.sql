-- Collection Play Macroeconomics v5:
-- 1. Retire unused Card Salvage Forge (`app.salvage_forge_burn`): bulk cards trade on the Marketplace.
-- 2. Bounded `0.60x` (`600`-coin) Overstock/Clearance Floor on `scarcity-depletion-v2-smooth` (`max(3/5, N/W)`).
-- 3. Preserve surge drip spot price by pinning `normal_quantity >= total` on `origin = 'surge'`.
-- 4. Automated Set Release & Spoiler-Season Phantom Preview Schedule (`release_date - 8 days` Pre-Prerelease Thursday 00:00 UTC)
--    with relative print-run supply ratios (`1.00x` Standard, `0.65x` Innovation, `0.25x` Limited/Collector/Vintage).
BEGIN;

-- 1. Retire unused Salvage Forge table (pure paper-Magic Marketplace bulk circulation).
DROP TABLE IF EXISTS app.salvage_forge_burn;

-- 2. Bounded `0.60x` (3/5) overstock/clearance floor on `scarcity-depletion-v2-smooth`
--    (keeps legacy `scarcity-depletion-v1` strictly at `>= 1.00x`).
CREATE OR REPLACE FUNCTION app.window_unit_price(p_policy app.supply_pricing_policy, p_remaining numeric)
RETURNS numeric LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = '' AS $$
DECLARE
  w numeric := p_policy.window_starting_quantity;
  r numeric := p_remaining;
  sc_num numeric;
  sc_den numeric;
  n numeric;
  d numeric;
  result numeric;
BEGIN
  IF r < 0 OR r > w OR scale(r) <> 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid pricing remainder';
  END IF;

  IF p_policy.formula_ref = 'scarcity-depletion-v2-smooth' THEN
    -- Bounded scarcity/overstock ratio: max(3/5, N/W) = greatest(3*W, 5*N) / (5*W).
    sc_num := greatest(3 * w, 5 * p_policy.normal_quantity);
    sc_den := 5 * w;
    IF (10 * r) < (3 * w) THEN
      n := p_policy.base_price_coins * p_policy.modifier_numerator * sc_num
           * (21 * w * w - 66 * w * r + 100 * r * r);
      d := 6 * p_policy.modifier_denominator * sc_den * w * w;
    ELSE
      n := p_policy.base_price_coins * p_policy.modifier_numerator * sc_num * (2 * w - r);
      d := p_policy.modifier_denominator * sc_den * w;
    END IF;
  ELSE
    n := p_policy.base_price_coins * p_policy.modifier_numerator * greatest(w, p_policy.normal_quantity)
         * (2 * w - r);
    d := p_policy.modifier_denominator * w * w;
  END IF;

  result := div(n + d - 1, d);
  IF result >= power(10::numeric, 78) THEN
    RAISE EXCEPTION USING ERRCODE = '22003', MESSAGE = 'price exceeds application amount precision';
  END IF;
  RETURN result;
END $$;

-- 3. Ensure `origin = 'surge'` preserves spot price cleanly without triggering overstock markdown.
CREATE OR REPLACE FUNCTION app.publish_supply_window(
  p_recipe uuid,
  p_quantity numeric,
  p_normal numeric,
  p_modifier_n numeric,
  p_modifier_d numeric,
  p_modifier_ref text,
  p_revision text,
  p_origin text,
  p_drop uuid,
  p_allocation_ref text,
  p_coverage text
) RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  recipe app.booster_recipe;
  product app.booster_product;
  existing app.supply_pricing_policy;
  prev_policy app.supply_pricing_policy;
  payload jsonb;
  existing_remaining numeric;
  total numeric;
  effective_normal numeric := p_normal;
  created uuid;
BEGIN
  IF p_quantity IS NULL OR p_normal IS NULL OR NOT (p_quantity > 0 AND p_quantity < power(10::numeric, 78) AND scale(p_quantity) = 0)
  OR NOT (p_normal > 0 AND p_normal < power(10::numeric, 78) AND scale(p_normal) = 0)
  OR p_modifier_n IS NULL OR p_modifier_d IS NULL OR NOT (p_modifier_n > 0 AND p_modifier_n < power(10::numeric, 78) AND scale(p_modifier_n) = 0)
  OR NOT (p_modifier_d > 0 AND p_modifier_d < power(10::numeric, 78) AND scale(p_modifier_d) = 0)
  OR p_modifier_ref IS NULL OR p_modifier_ref !~ '^sha256:[0-9a-f]{64}$'
  OR p_allocation_ref IS NULL OR p_allocation_ref !~ '^sha256:[0-9a-f]{64}$'
  OR p_revision IS NULL OR length(p_revision) NOT BETWEEN 1 AND 128
  OR p_origin IS NULL OR p_origin NOT IN ('baseline', 'quarterly', 'introduction', 'surge') THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid qualified allocation or price inputs';
  END IF;
  PERFORM app.lock_valuation_catalogue(true);
  SELECT * INTO STRICT recipe FROM app.booster_recipe WHERE id = p_recipe;
  IF recipe.qualified_at IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'recipe not qualified';
  END IF;
  SELECT * INTO STRICT product FROM app.booster_product WHERE id = recipe.product_id FOR NO KEY UPDATE;
  payload := jsonb_build_object(
    'recipe', p_recipe,
    'quantity', p_quantity::text,
    'normal', p_normal::text,
    'modifierN', p_modifier_n::text,
    'modifierD', p_modifier_d::text,
    'modifierRef', p_modifier_ref,
    'origin', p_origin,
    'drop', p_drop,
    'allocation', p_allocation_ref,
    'coverage', p_coverage
  );
  SELECT * INTO existing FROM app.supply_pricing_policy WHERE revision_ref = p_revision;
  IF FOUND THEN
    IF existing.product_id <> product.id OR existing.publication_payload <> payload THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'publication identity reused for different allocation';
    END IF;
    RETURN existing.id;
  END IF;

  SELECT coalesce(sum(s.remaining_quantity), 0) INTO existing_remaining
  FROM app.supply_stock s
  JOIN app.booster_recipe r ON r.id = s.recipe_id
  WHERE r.product_id = product.id;

  total := existing_remaining + p_quantity;
  IF p_origin = 'surge' AND product.current_pricing_policy_id IS NOT NULL THEN
    SELECT * INTO prev_policy FROM app.supply_pricing_policy WHERE id = product.current_pricing_policy_id;
    IF existing_remaining * 20 >= prev_policy.window_starting_quantity * 3 AND existing_remaining > 0 THEN
      total := greatest(total, div(prev_policy.window_starting_quantity * total + existing_remaining - 1, existing_remaining));
    ELSE
      total := greatest(total, div(20 * total + 2, 3));
    END IF;
    -- Surge drips preserve spot price cleanly without triggering overstock discount.
    effective_normal := greatest(p_normal, total);
  END IF;

  PERFORM app.advance_valuation_catalogue();
  INSERT INTO app.supply_pricing_policy(
    product_id, revision_ref, base_price_coins, product_modifier_ref, window_starting_quantity,
    normal_quantity, published_at, formula_ref, modifier_numerator, modifier_denominator, publication_payload
  ) VALUES (
    product.id, p_revision, 1000, p_modifier_ref, total, effective_normal, clock_timestamp(),
    'scarcity-depletion-v2-smooth', p_modifier_n, p_modifier_d, payload
  ) RETURNING id INTO created;

  UPDATE app.booster_product
  SET current_pricing_policy_id = created, pricing_revision = pricing_revision + 1
  WHERE id = product.id;

  UPDATE app.supply_stock s
  SET pricing_policy_id = created
  FROM app.booster_recipe r
  WHERE r.id = s.recipe_id AND r.product_id = product.id AND s.remaining_quantity > 0;

  INSERT INTO app.supply_stock(
    recipe_id, drop_id, origin, pricing_policy_id, starting_quantity, remaining_quantity, revision, allocation_ref, coverage_ref
  ) VALUES (
    p_recipe, p_drop, p_origin, created, p_quantity, p_quantity, 0, p_allocation_ref, p_coverage
  );
  RETURN created;
END $$;

-- 4. Automated Set Release, Pre-Prerelease Thursday (-8d 00:00 UTC), & Spoiler Phantom Preview Schedule.
CREATE TABLE app.automated_release_schedule (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  set_code text NOT NULL UNIQUE CHECK (set_code ~ '^[A-Z0-9]{2,16}$'),
  set_name text NOT NULL CHECK (length(btrim(set_name)) BETWEEN 1 AND 200),
  set_type text NOT NULL CHECK (length(btrim(set_type)) BETWEEN 1 AND 64),
  global_release_date date NOT NULL,
  pre_prerelease_at timestamptz GENERATED ALWAYS AS (
    ((global_release_date - interval '8 days')::timestamp AT TIME ZONE 'UTC')
  ) STORED,
  supply_tier text NOT NULL CHECK (supply_tier IN ('standard_premier', 'innovation_supplemental', 'limited_collector')),
  relative_supply_ratio_bps integer NOT NULL CHECK (relative_supply_ratio_bps BETWEEN 1000 AND 10000),
  spoiled_card_count integer NOT NULL DEFAULT 0 CHECK (spoiled_card_count >= 0),
  expected_set_size integer NOT NULL CHECK (expected_set_size > 0),
  has_verified_collation_sheets boolean NOT NULL DEFAULT false,
  phase text NOT NULL CHECK (phase IN (
    'announced',
    'spoiler_open_play_only',
    'spoiler_phantom_preview',
    'awaiting_collation_verification',
    'pre_prerelease_live'
  )),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX automated_release_schedule_phase_idx
  ON app.automated_release_schedule (phase, pre_prerelease_at ASC);

ALTER TABLE app.automated_release_schedule ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.automated_release_schedule FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.automated_release_schedule FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.automated_release_schedule TO authenticated, service_role;

CREATE POLICY authenticated_automated_release_read ON app.automated_release_schedule
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

COMMIT;
