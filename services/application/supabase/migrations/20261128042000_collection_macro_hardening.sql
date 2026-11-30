-- Tier 2 Collection Play Macroeconomic Hardening:
-- 1. Account maturity gate: 7 days + 25 real matchmade all-human Collection Play games (>=10 distinct opponents)
-- 2. Private competitive=true room ban
-- 3. Smooth v2 pack supply curve (scarcity-depletion-v2-smooth), surge origin, multi-recipe product scoping fix, wave release gates
-- 4. Anonymized Marketplace, seller-deducted 3% coin burn (micro-lot exempt <25 unit or <34 total),
--    Buy Orders, partial-lot fills, Day-1 Buy-Only guard (30d median band / thin-market ceiling / 1,000/day cap / lowest-ask)
-- 5. Hardened Direct Trades (maturity required, zero overlapping assets across both trade_offer and trade_session)
-- 6. Hardened Human-vs-Human and AI Ante (maturity required, all-seat positive stakes, 1v1 fair-format AI Ante <=200,
--    600/day & 3-match/day Free/Patreon-identical AI win bucket, lent/custom-AI deck ban)
-- 7. Hardened Predictions (maturity required, 24h pre-observation trading cutoff)
-- 8. Hybrid Ranked Ladder policy support, watermarked single-format peak payouts, daily win +1/+2 weighting,
--    Pick-2-of-5 Foundations Welcome Half-Deck claim ledger, and Zero-Coin Card Salvage Forge burn ledger.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Account Maturity Gate (7 days + 25 real matchmade PvP >= 10 distinct opponents)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.trade_restricted(p_created timestamptz, p_evaluated timestamptz, p_games numeric)
RETURNS boolean LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT NOT coalesce(
    p_evaluated >= p_created
    AND extract(epoch FROM (p_evaluated - p_created)) >= 604800
    AND p_games >= 25,
    false
  )
$$;

CREATE FUNCTION app.trade_restricted_v2(
  p_created timestamptz,
  p_evaluated timestamptz,
  p_games numeric,
  p_distinct_opponents numeric
) RETURNS boolean LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT NOT coalesce(
    p_evaluated >= p_created
    AND extract(epoch FROM (p_evaluated - p_created)) >= 604800
    AND p_games >= 25
    AND p_distinct_opponents >= 10,
    false
  )
$$;

REVOKE ALL ON FUNCTION app.trade_restricted_v2(timestamptz, timestamptz, numeric, numeric)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.trade_restricted_v2(timestamptz, timestamptz, numeric, numeric)
  TO service_role, authenticated;

CREATE OR REPLACE FUNCTION app.account_trade_restricted(p_account uuid) RETURNS boolean
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
  WITH qualifying AS (
    SELECT p.id AS participation_id, m.id AS match_id
    FROM app.game_participation p
    JOIN app.game g ON g.id = p.game_id
    JOIN app.match m ON m.id = g.match_id
    JOIN app.room r ON r.id = m.room_id
    WHERE p.account_id = p_account
      AND p.real_game
      AND r.queue_claim_receipt_id IS NOT NULL
      AND m.mode = 'collection'
      AND NOT EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind <> 'human'
      )
  ),
  opponents AS (
    SELECT DISTINCT opp.account_id
    FROM qualifying q
    JOIN app.match_seat opp ON opp.match_id = q.match_id
    WHERE opp.controller_kind = 'human'
      AND opp.account_id IS NOT NULL
      AND opp.account_id <> p_account
  )
  SELECT coalesce((
    SELECT app.trade_restricted_v2(
      a.created_at,
      clock_timestamp(),
      (SELECT count(*)::numeric FROM qualifying),
      (SELECT count(*)::numeric FROM opponents)
    )
    FROM app.account a
    WHERE a.id = p_account
  ), true)
$$;

CREATE OR REPLACE VIEW app.account_qualifying_count WITH (security_invoker = true) AS
  WITH qualifying AS (
    SELECT p.account_id, p.id AS participation_id, m.id AS match_id
    FROM app.game_participation p
    JOIN app.game g ON g.id = p.game_id
    JOIN app.match m ON m.id = g.match_id
    JOIN app.room r ON r.id = m.room_id
    WHERE p.real_game
      AND r.queue_claim_receipt_id IS NOT NULL
      AND m.mode = 'collection'
      AND NOT EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind <> 'human'
      )
  )
  SELECT
    a.id,
    a.id AS account_id,
    count(DISTINCT q.participation_id) AS qualifying_games,
    floor(extract(epoch FROM (statement_timestamp() - a.created_at)) / 86400)::bigint AS age_days,
    app.trade_restricted_v2(
      a.created_at,
      statement_timestamp(),
      count(DISTINCT q.participation_id)::numeric,
      count(DISTINCT opp.account_id) FILTER (
        WHERE opp.controller_kind = 'human' AND opp.account_id IS NOT NULL AND opp.account_id <> a.id
      )::numeric
    ) AS restricted,
    count(DISTINCT opp.account_id) FILTER (
      WHERE opp.controller_kind = 'human' AND opp.account_id IS NOT NULL AND opp.account_id <> a.id
    ) AS distinct_opponents
  FROM app.account a
  LEFT JOIN qualifying q ON q.account_id = a.id
  LEFT JOIN app.match_seat opp ON opp.match_id = q.match_id
  GROUP BY a.id;

-- ---------------------------------------------------------------------------
-- 2. Private competitive=true room ban
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.guard_private_room_competitive() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF NEW.competitive AND NEW.queue_claim_receipt_id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'private rooms cannot enable competitive rewards or ranking';
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER private_room_no_competitive
  BEFORE INSERT OR UPDATE OF competitive, queue_claim_receipt_id ON app.room
  FOR EACH ROW EXECUTE FUNCTION app.guard_private_room_competitive();

REVOKE ALL ON FUNCTION app.guard_private_room_competitive()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 3. Smooth v2 Supply Curve, Surge Origin, Multi-Recipe Scoping Fix & Wave Gates
-- ---------------------------------------------------------------------------
DO $$
DECLARE
  c record;
BEGIN
  FOR c IN
    SELECT conname FROM pg_constraint
    WHERE conrelid = 'app.supply_pricing_policy'::regclass
      AND contype = 'c'
      AND pg_get_constraintdef(oid) LIKE '%formula_ref%'
  LOOP
    EXECUTE format('ALTER TABLE app.supply_pricing_policy DROP CONSTRAINT %I', c.conname);
  END LOOP;

  FOR c IN
    SELECT conname FROM pg_constraint
    WHERE conrelid = 'app.supply_stock'::regclass
      AND contype = 'c'
      AND pg_get_constraintdef(oid) LIKE '%introduction%'
      AND pg_get_constraintdef(oid) LIKE '%starting_quantity%'
  LOOP
    EXECUTE format('ALTER TABLE app.supply_stock DROP CONSTRAINT %I', c.conname);
  END LOOP;
END $$;

ALTER TABLE app.supply_pricing_policy
  ADD CONSTRAINT supply_pricing_policy_formula_v2
  CHECK (base_price_coins = 1000 AND formula_ref IN ('scarcity-depletion-v1', 'scarcity-depletion-v2-smooth'));

ALTER TABLE app.supply_stock
  ADD CONSTRAINT supply_stock_origin_v2
  CHECK (starting_quantity > 0 AND origin IN ('baseline', 'quarterly', 'introduction', 'surge'));

ALTER TABLE app.supply_stock
  ADD COLUMN IF NOT EXISTS release_started_at timestamptz,
  ADD COLUMN IF NOT EXISTS wave_interval_seconds integer CHECK (wave_interval_seconds IS NULL OR wave_interval_seconds > 0),
  ADD COLUMN IF NOT EXISTS wave_count integer CHECK (wave_count IS NULL OR wave_count BETWEEN 1 AND 12);

CREATE OR REPLACE FUNCTION app.window_unit_price(p_policy app.supply_pricing_policy, p_remaining numeric)
RETURNS numeric LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = '' AS $$
DECLARE
  w numeric := p_policy.window_starting_quantity;
  r numeric := p_remaining;
  n numeric;
  d numeric;
  result numeric;
BEGIN
  IF r < 0 OR r > w OR scale(r) <> 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid pricing remainder';
  END IF;
  IF p_policy.formula_ref = 'scarcity-depletion-v2-smooth' AND (10 * r) < (3 * w) THEN
    n := p_policy.base_price_coins * p_policy.modifier_numerator * greatest(w, p_policy.normal_quantity)
         * (21 * w * w - 66 * w * r + 100 * r * r);
    d := 6 * p_policy.modifier_denominator * w * w * w;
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
  surge_floor numeric;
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

  -- Multi-recipe product scoping fix: sum and rebind across every recipe belonging to product.id.
  SELECT coalesce(sum(s.remaining_quantity), 0) INTO existing_remaining
  FROM app.supply_stock s
  JOIN app.booster_recipe r ON r.id = s.recipe_id
  WHERE r.product_id = product.id;

  total := existing_remaining + p_quantity;
  IF p_origin = 'surge' AND product.current_pricing_policy_id IS NOT NULL THEN
    SELECT * INTO prev_policy FROM app.supply_pricing_policy WHERE id = product.current_pricing_policy_id;
    -- Match policy.rs::compute_surge_window_starting: preserve r = R/W_prev when r >= 0.15,
    -- else restore r_eff >= 0.15 via ceil(20 * total / 3).
    IF existing_remaining * 20 >= prev_policy.window_starting_quantity * 3 AND existing_remaining > 0 THEN
      total := greatest(total, div(prev_policy.window_starting_quantity * total + existing_remaining - 1, existing_remaining));
    ELSE
      total := greatest(total, div(20 * total + 2, 3));
    END IF;
  END IF;

  PERFORM app.advance_valuation_catalogue();
  INSERT INTO app.supply_pricing_policy(
    product_id, revision_ref, base_price_coins, product_modifier_ref, window_starting_quantity,
    normal_quantity, published_at, formula_ref, modifier_numerator, modifier_denominator, publication_payload
  ) VALUES (
    product.id, p_revision, 1000, p_modifier_ref, total, p_normal, clock_timestamp(),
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

-- ---------------------------------------------------------------------------
-- 4. Marketplace Hardening: 3% Seller-Deducted Fee Burn, Anonymization,
--    Buy Orders, Partial-Lot Fills, and Day-1 Buy-Only Restrictions
-- ---------------------------------------------------------------------------
DO $$
DECLARE
  c record;
  dropped_rev_count integer := 0;
BEGIN
  FOR c IN
    SELECT conname FROM pg_constraint
    WHERE conrelid = 'app.asset_hold'::regclass
      AND contype = 'c'
      AND pg_get_constraintdef(oid) LIKE '%purpose%'
      AND conname <> 'ante_hold_parent_purpose'
      AND pg_get_constraintdef(oid) NOT LIKE '%ante_commitment_id%'
  LOOP
    EXECUTE format('ALTER TABLE app.asset_hold DROP CONSTRAINT %I', c.conname);
  END LOOP;

  FOR c IN
    SELECT conname FROM pg_constraint
    WHERE conrelid = 'app.market_listing'::regclass
      AND contype = 'c'
      AND pg_get_constraintdef(oid) ~ 'revision\s*=\s*\(?1\)?'
  LOOP
    EXECUTE format('ALTER TABLE app.market_listing DROP CONSTRAINT %I', c.conname);
    dropped_rev_count := dropped_rev_count + 1;
  END LOOP;

  IF dropped_rev_count = 0 THEN
    RAISE EXCEPTION 'expected app.market_listing revision = 1 check constraint was not found';
  END IF;
END $$;

ALTER TABLE app.asset_hold
  ADD CONSTRAINT asset_hold_purpose_v2
  CHECK (purpose IN ('trade', 'listing', 'prediction', 'ante', 'market_buy_order', 'event_entry'));

ALTER TABLE app.market_listing
  ADD CONSTRAINT market_listing_revision_positive
  CHECK (revision >= 1 AND scale(revision) = 0);

CREATE OR REPLACE FUNCTION app.guard_market_listing() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market history cannot be deleted';
  END IF;
  IF TG_OP = 'UPDATE' AND (
    OLD.state <> 'listed'
    OR (NEW.id, NEW.seller_id, NEW.asset_definition_id, NEW.hold_id, NEW.quantity, NEW.total_price_coins)
       IS DISTINCT FROM (OLD.id, OLD.seller_id, OLD.asset_definition_id, OLD.hold_id, OLD.quantity, OLD.total_price_coins)
    OR NEW.remaining_quantity > OLD.remaining_quantity
    OR NEW.revision < OLD.revision
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market terms and terminal facts cannot change';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = NEW.asset_definition_id AND kind IN ('card', 'pack')) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market lot must be one card printing or pack product';
  END IF;
  RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION app.validate_market_commitment(p_listing uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  listing app.market_listing;
  hold app.asset_hold;
BEGIN
  SELECT * INTO STRICT listing FROM app.market_listing WHERE id = p_listing;
  SELECT * INTO STRICT hold FROM app.asset_hold WHERE id = listing.hold_id;
  IF hold.purpose <> 'listing' OR hold.commitment_ref <> listing.id::text
  OR NOT EXISTS (SELECT 1 FROM app.asset_owner WHERE id = hold.owner_id AND account_id = listing.seller_id)
  OR hold.state <> (CASE listing.state WHEN 'listed' THEN 'held' WHEN 'sold' THEN 'consumed' ELSE 'released' END)
  OR NOT EXISTS (
    SELECT 1 FROM app.ledger_operation
    WHERE id = hold.operation_id AND kind = 'market_listing' AND source_scope = 'market_listing'
      AND source_ref = listing.id::text AND actor_account_id = listing.seller_id AND state = 'committed'
  )
  OR (SELECT count(*) FROM app.hold_line WHERE hold_id = hold.id) <> 1
  OR (listing.state = 'listed' AND NOT EXISTS (
    SELECT 1 FROM app.hold_line l JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    WHERE l.hold_id = hold.id AND i.asset_definition_id = listing.asset_definition_id AND l.quantity = listing.remaining_quantity
  )) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market hold must match its exact source lot';
  END IF;
  IF listing.state = 'sold' AND NOT EXISTS (
    SELECT 1 FROM app.ledger_operation
    WHERE id = listing.settlement_operation_id AND kind = 'market_purchase'
      AND source_scope IN ('market_purchase', 'market_fill')
      AND actor_account_id = listing.buyer_id AND state = 'committed'
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market settlement source is missing';
  END IF;
END $$;

CREATE OR REPLACE FUNCTION app.guard_exchange_hold_line() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
DECLARE
  hold app.asset_hold;
BEGIN
  SELECT * INTO STRICT hold FROM app.asset_hold WHERE id = NEW.hold_id FOR NO KEY UPDATE;
  IF hold.purpose = 'trade' AND (TG_OP <> 'INSERT' OR EXISTS (SELECT 1 FROM app.trade_offer WHERE sender_hold_id = hold.id AND sealed_at IS NOT NULL)) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'offered hold contents are immutable';
  END IF;
  IF hold.purpose IN ('listing', 'market_buy_order') THEN
    IF TG_OP = 'INSERT' AND (
      (hold.purpose = 'listing' AND EXISTS (SELECT 1 FROM app.market_listing WHERE hold_id = hold.id))
      OR (hold.purpose = 'market_buy_order' AND EXISTS (SELECT 1 FROM app.market_buy_order WHERE hold_id = hold.id))
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'listed hold contents are immutable';
    END IF;
    IF TG_OP = 'UPDATE' AND (
      NEW.hold_id <> OLD.hold_id
      OR NEW.inventory_asset_id <> OLD.inventory_asset_id
      OR NEW.quantity <= 0
      OR NEW.quantity >= OLD.quantity
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'partial fill hold updates must strictly reduce held quantity';
    END IF;
  END IF;
  RETURN NEW;
END $$;

CREATE FUNCTION app.marketplace_fee_coins(p_unit_price numeric, p_order_total numeric) RETURNS numeric
LANGUAGE sql IMMUTABLE STRICT SET search_path = '' AS $$
  SELECT CASE
    WHEN p_unit_price < 25 OR p_order_total < 34 THEN 0::numeric
    ELSE div(p_order_total * 3, 100)
  END
$$;

REVOKE ALL ON FUNCTION app.marketplace_fee_coins(numeric, numeric)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.marketplace_fee_coins(numeric, numeric)
  TO service_role, authenticated;

ALTER TABLE app.market_listing
  ADD COLUMN IF NOT EXISTS fee_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (fee_coins >= 0 AND fee_coins <= total_price_coins AND scale(fee_coins) = 0),
  ADD COLUMN IF NOT EXISTS remaining_quantity numeric(78,0);

UPDATE app.market_listing
SET remaining_quantity = CASE WHEN state = 'listed' THEN quantity ELSE 0 END
WHERE remaining_quantity IS NULL;

ALTER TABLE app.market_listing
  ALTER COLUMN remaining_quantity SET NOT NULL,
  ADD CONSTRAINT market_listing_remaining_bounds
    CHECK (remaining_quantity >= 0 AND remaining_quantity <= quantity AND scale(remaining_quantity) = 0);

-- Buy Orders table (escrowed coins in app.asset_hold, anonymized publicly)
CREATE TABLE app.market_buy_order (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  buyer_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  asset_definition_id uuid NOT NULL REFERENCES app.asset_definition(id) ON DELETE RESTRICT,
  hold_id uuid NOT NULL UNIQUE REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  quantity numeric(78,0) NOT NULL CHECK (quantity > 0 AND scale(quantity) = 0),
  remaining_quantity numeric(78,0) NOT NULL CHECK (remaining_quantity >= 0 AND remaining_quantity <= quantity AND scale(remaining_quantity) = 0),
  unit_price_coins numeric(78,0) NOT NULL CHECK (unit_price_coins > 0 AND scale(unit_price_coins) = 0),
  state text NOT NULL CHECK (state IN ('open', 'filled', 'canceled')),
  revision numeric(78,0) NOT NULL DEFAULT 1 CHECK (revision >= 1 AND scale(revision) = 0),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX market_buy_order_asset_open_idx
  ON app.market_buy_order (asset_definition_id, unit_price_coins DESC, created_at ASC)
  WHERE state = 'open';
CREATE INDEX market_buy_order_buyer_idx ON app.market_buy_order (buyer_id, state);

ALTER TABLE app.market_buy_order ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.market_buy_order FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.market_buy_order FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, asset_definition_id, quantity, remaining_quantity, unit_price_coins, state, revision, created_at)
  ON app.market_buy_order TO authenticated;
GRANT SELECT ON app.market_buy_order TO service_role;
CREATE POLICY public_or_own_buy_order_read ON app.market_buy_order
  FOR SELECT TO authenticated
  USING (
    (SELECT app.current_account_id()) IS NOT NULL
    AND (state = 'open' OR (SELECT app.current_account_id()) = buyer_id)
  );

CREATE TRIGGER market_buy_order_no_delete
  BEFORE DELETE ON app.market_buy_order
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- Market Fill table (immutable append-only fill ledger for whole/partial listing fills & buy-order fills)
CREATE TABLE app.market_fill (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  listing_id uuid REFERENCES app.market_listing(id) ON DELETE RESTRICT,
  buy_order_id uuid REFERENCES app.market_buy_order(id) ON DELETE RESTRICT,
  seller_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  buyer_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  asset_definition_id uuid NOT NULL REFERENCES app.asset_definition(id) ON DELETE RESTRICT,
  quantity numeric(78,0) NOT NULL CHECK (quantity > 0 AND scale(quantity) = 0),
  unit_price_coins numeric(78,0) NOT NULL CHECK (unit_price_coins > 0 AND scale(unit_price_coins) = 0),
  order_total_coins numeric(78,0) NOT NULL CHECK (order_total_coins > 0 AND scale(order_total_coins) = 0),
  fee_coins numeric(78,0) NOT NULL CHECK (fee_coins >= 0 AND fee_coins <= order_total_coins AND scale(fee_coins) = 0),
  seller_net_coins numeric(78,0) NOT NULL CHECK (seller_net_coins = order_total_coins - fee_coins),
  settlement_operation_id uuid NOT NULL UNIQUE REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  buyer_restricted boolean NOT NULL DEFAULT false,
  seller_restricted boolean NOT NULL DEFAULT false,
  filled_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (seller_id <> buyer_id),
  CHECK ((listing_id IS NOT NULL)::integer + (buy_order_id IS NOT NULL)::integer = 1)
);

CREATE INDEX market_fill_asset_time_idx ON app.market_fill (asset_definition_id, filled_at DESC);
CREATE INDEX market_fill_buyer_time_idx ON app.market_fill (buyer_id, filled_at DESC);

ALTER TABLE app.market_fill ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.market_fill FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.market_fill FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.market_fill TO service_role;
GRANT SELECT (id, listing_id, buy_order_id, asset_definition_id, quantity, unit_price_coins, order_total_coins, fee_coins, seller_net_coins, filled_at)
  ON app.market_fill TO authenticated;
CREATE POLICY own_market_fill_read ON app.market_fill
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IN (seller_id, buyer_id));

CREATE TRIGGER market_fill_immutable
  BEFORE UPDATE OR DELETE ON app.market_fill
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- Anonymize Marketplace public visibility: revoke seller_id/buyer_id direct reads from authenticated.
REVOKE SELECT ON app.market_listing FROM authenticated;
GRANT SELECT (id, asset_definition_id, quantity, remaining_quantity, total_price_coins, state, revision)
  ON app.market_listing TO authenticated;

CREATE OR REPLACE VIEW app.market_listing_public WITH (security_invoker = true) AS
  SELECT id, asset_definition_id, quantity, remaining_quantity, total_price_coins, state, revision
  FROM app.market_listing
  WHERE state = 'listed';

CREATE OR REPLACE VIEW app.market_buy_order_public WITH (security_invoker = true) AS
  SELECT id, asset_definition_id, quantity, remaining_quantity, unit_price_coins, state, revision, created_at
  FROM app.market_buy_order
  WHERE state = 'open';

GRANT SELECT ON app.market_listing_public, app.market_buy_order_public TO authenticated, service_role;

CREATE OR REPLACE FUNCTION app.market_listing_json(p_listing app.market_listing, p_actor uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE result jsonb;
BEGIN
  result := jsonb_build_object(
    'id', p_listing.id,
    'assetId', p_listing.asset_definition_id,
    'quantity', p_listing.quantity::text,
    'remainingQuantity', p_listing.remaining_quantity::text,
    'totalPrice', p_listing.total_price_coins::text,
    'feeCoins', p_listing.fee_coins::text,
    'state', p_listing.state,
    'revision', p_listing.revision::text,
    'isOwnListing', (p_actor = p_listing.seller_id)
  );
  IF p_actor = p_listing.seller_id THEN
    result := result || jsonb_build_object('sellerId', p_listing.seller_id);
  END IF;
  IF p_actor IN (p_listing.seller_id, p_listing.buyer_id) THEN
    result := result || jsonb_build_object(
      'paidCoins', p_listing.paid_coins::text,
      'completedAt', CASE WHEN p_listing.completed_at IS NULL THEN NULL ELSE to_char(p_listing.completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') END,
      'assessment', p_listing.assessment
    );
    IF p_actor = p_listing.buyer_id THEN
      result := result || jsonb_build_object('buyerId', p_listing.buyer_id);
    END IF;
  END IF;
  RETURN result;
END $$;

CREATE OR REPLACE FUNCTION app.market_listing_view(p_listing app.market_listing, p_actor uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE
  original jsonb := app.market_listing_json(p_listing, p_actor);
  asset jsonb;
BEGIN
  SELECT app.asset_identity_json(d) INTO asset FROM app.asset_definition d WHERE id = p_listing.asset_definition_id;
  -- Public listings are strictly anonymized: counterparty identity is never disclosed.
  RETURN (original - ARRAY['sellerId', 'buyerId', 'paidCoins', 'completedAt', 'assessment']) || jsonb_build_object(
    'seller', NULL,
    'asset', asset,
    'participant', CASE WHEN p_actor IN (p_listing.seller_id, p_listing.buyer_id) AND p_listing.state = 'sold' THEN
      jsonb_build_object(
        'paidCoins', original->'paidCoins',
        'feeCoins', original->'feeCoins',
        'completedAt', original->'completedAt',
        'settlement', app.settlement_assessment_json(original->'assessment')
      )
    END
  );
END $$;

-- Update exchange conservation:
-- - trade_settlement (trade_offer and trade_session): strictly zero-sum across all assets (0% Direct Trade fee)
-- - market_purchase (market_listing or market_fill): strictly zero-sum on cards/packs, exact -fee_coins coin burn
CREATE OR REPLACE FUNCTION app.check_exchange_conservation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  op_kind text;
  op_state text;
  expected_fee numeric := 0;
  coin_def_id uuid;
BEGIN
  SELECT o.kind, o.state INTO op_kind, op_state FROM app.ledger_operation o WHERE o.id = NEW.id;
  IF op_state <> 'committed' OR op_kind NOT IN ('trade_settlement', 'market_purchase') THEN
    RETURN NULL;
  END IF;

  IF op_kind = 'trade_settlement' THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.trade_offer t JOIN app.ledger_operation o ON o.id = t.settlement_operation_id
      WHERE o.id = NEW.id AND t.state = 'accepted' AND o.source_scope = 'trade_settlement'
        AND o.source_ref = t.id::text AND o.actor_account_id = t.recipient_id
    ) AND NOT EXISTS (
      SELECT 1 FROM app.trade_session s JOIN app.ledger_operation o ON o.id = s.settlement_operation_id
      WHERE o.id = NEW.id AND s.state = 'completed' AND o.source_scope = 'trade_session_settlement'
        AND o.source_ref = s.id::text AND o.actor_account_id IN (s.initiator_id, s.counterparty_id)
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'exchange operation requires its accepted domain source';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM app.ledger_posting WHERE operation_id = NEW.id)
    OR EXISTS (
      SELECT 1 FROM app.ledger_posting p JOIN app.inventory_asset i ON i.id = p.inventory_asset_id
      WHERE p.operation_id = NEW.id GROUP BY i.asset_definition_id
      HAVING sum(CASE WHEN p.direction = 'debit' THEN -p.quantity ELSE p.quantity END) <> 0
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'exchange must conserve every asset definition';
    END IF;
    RETURN NULL;
  END IF;

  -- market_purchase: match either a sold market_listing or an immutable market_fill row
  SELECT f.fee_coins INTO expected_fee
  FROM app.market_fill f
  JOIN app.ledger_operation o ON o.id = f.settlement_operation_id
  WHERE o.id = NEW.id AND o.source_scope IN ('market_purchase', 'market_fill')
    AND o.actor_account_id IN (f.buyer_id, f.seller_id);

  IF NOT FOUND THEN
    SELECT l.fee_coins INTO expected_fee
    FROM app.market_listing l
    JOIN app.ledger_operation o ON o.id = l.settlement_operation_id
    WHERE o.id = NEW.id AND l.state = 'sold' AND o.source_scope = 'market_purchase'
      AND o.source_ref = l.id::text AND o.actor_account_id = l.buyer_id;
    IF NOT FOUND THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'exchange operation requires its accepted domain source';
    END IF;
  END IF;

  SELECT id INTO STRICT coin_def_id FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  IF NOT EXISTS (SELECT 1 FROM app.ledger_posting WHERE operation_id = NEW.id)
  OR (expected_fee > 0 AND NOT EXISTS (
    SELECT 1 FROM app.ledger_posting p JOIN app.inventory_asset i ON i.id = p.inventory_asset_id
    WHERE p.operation_id = NEW.id AND i.asset_definition_id = coin_def_id
  ))
  OR EXISTS (
    SELECT 1 FROM app.ledger_posting p JOIN app.inventory_asset i ON i.id = p.inventory_asset_id
    WHERE p.operation_id = NEW.id
    GROUP BY i.asset_definition_id
    HAVING sum(CASE WHEN p.direction = 'debit' THEN -p.quantity ELSE p.quantity END)
      <> CASE WHEN i.asset_definition_id = coin_def_id THEN -expected_fee ELSE 0 END
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market purchase must conserve assets and burn exact seller fee';
  END IF;
  RETURN NULL;
END $$;

-- Helper: validate Day-1 Buy-Only Marketplace price band & thin-market 1,000 coins/day cap
-- Aligned with services/application/src/onboarding.rs::validate_restricted_marketplace_buy.
CREATE FUNCTION app.check_restricted_market_buy(
  p_buyer uuid,
  p_asset uuid,
  p_unit_price numeric,
  p_order_total numeric,
  p_require_lowest_ask boolean
) RETURNS text LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  utc_day_start timestamptz := date_trunc('day', clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC';
  spent_today numeric := 0;
  escrowed_open numeric := 0;
  lowest_ask numeric;
  mature_sales bigint := 0;
  mature_pairs bigint := 0;
  median_price numeric;
  band_low numeric;
  band_high numeric;
  asset_kind text;
  asset_recipe_id uuid;
  rarity_val text;
  pack_quote jsonb;
  pack_unit_price numeric;
  rarity_ceiling numeric;
BEGIN
  IF p_require_lowest_ask THEN
    SELECT min(div(l.total_price_coins + l.quantity - 1, l.quantity)) INTO lowest_ask
    FROM app.market_listing l
    WHERE l.asset_definition_id = p_asset AND l.state = 'listed' AND l.remaining_quantity > 0;
    IF lowest_ask IS NOT NULL AND p_unit_price > lowest_ask THEN
      RETURN 'restricted accounts must purchase at the lowest available ask price';
    END IF;
  END IF;

  SELECT
    count(*),
    count(DISTINCT LEAST(f.buyer_id, f.seller_id)::text || ':' || GREATEST(f.buyer_id, f.seller_id)::text),
    percentile_disc(0.5) WITHIN GROUP (ORDER BY f.unit_price_coins)
  INTO mature_sales, mature_pairs, median_price
  FROM app.market_fill f
  WHERE f.asset_definition_id = p_asset
    AND NOT f.buyer_restricted
    AND NOT f.seller_restricted
    AND f.filled_at >= clock_timestamp() - interval '30 days';

  IF mature_sales >= 10 AND mature_pairs >= 5 AND median_price IS NOT NULL THEN
    band_low := div(median_price * 80, 100);
    band_high := div(median_price * 120 + 99, 100);
    IF p_unit_price < band_low OR p_unit_price > band_high THEN
      RETURN 'restricted purchase unit price is outside the 30-day rolling market median band';
    END IF;
  ELSE
    SELECT coalesce(sum(f.order_total_coins), 0) INTO spent_today
    FROM app.market_fill f
    WHERE f.buyer_id = p_buyer AND f.filled_at >= utc_day_start;

    SELECT coalesce(sum(o.remaining_quantity * o.unit_price_coins), 0) INTO escrowed_open
    FROM app.market_buy_order o
    WHERE o.buyer_id = p_buyer AND o.state = 'open';

    IF spent_today + escrowed_open + p_order_total > 1000 THEN
      RETURN 'restricted accounts are capped at 1,000 coins per UTC day on thin-market purchases and open buy orders';
    END IF;

    SELECT d.kind, d.recipe_id, p.rarity
    INTO asset_kind, asset_recipe_id, rarity_val
    FROM app.asset_definition d
    LEFT JOIN app.printing p ON p.id = d.printing_id
    WHERE d.id = p_asset;

    IF asset_kind = 'pack' THEN
      BEGIN
        pack_quote := app.quote_packs(asset_recipe_id, 1);
        pack_unit_price := (pack_quote->>'unitPrice')::numeric;
      EXCEPTION WHEN OTHERS THEN
        pack_unit_price := 1000;
      END;
      rarity_ceiling := div(coalesce(pack_unit_price, 1000) * 120 + 99, 100);
    ELSE
      rarity_ceiling := CASE coalesce(rarity_val, 'common')
        WHEN 'common' THEN 150
        WHEN 'uncommon' THEN 400
        WHEN 'rare' THEN 2500
        WHEN 'mythic' THEN 6000
        ELSE 150
      END;
    END IF;

    IF p_unit_price > rarity_ceiling THEN
      RETURN 'restricted purchase exceeds thin-market ceiling';
    END IF;
  END IF;

  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.check_restricted_market_buy(uuid, uuid, numeric, numeric, boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Listing creation blocked while trade_restricted (Day-1 Marketplace is Buy-Only)
CREATE OR REPLACE FUNCTION app.create_listing(p_actor uuid, p_asset uuid, p_quantity text, p_price text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  owner uuid;
  inventory uuid;
  listing uuid := gen_random_uuid();
  operation uuid;
  hold uuid;
  bundle jsonb;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_create', p_asset::text, jsonb_build_object('quantity', p_quantity, 'price', p_price));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;
  IF app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'marketplace selling unlocks at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  IF p_quantity IS NULL OR p_price IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' OR p_price !~ '^[1-9][0-9]{0,77}$'
  OR p_price::numeric < p_quantity::numeric
  OR NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = p_asset AND kind IN ('card', 'pack')) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'invalid whole-lot listing (minimum 1 coin per unit)'));
  END IF;
  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO inventory FROM app.inventory_asset WHERE owner_id = owner AND asset_definition_id = p_asset FOR NO KEY UPDATE;
  bundle := jsonb_build_array(jsonb_build_object('assetId', p_asset, 'quantity', p_quantity));
  IF inventory IS NULL OR NOT app.bundle_available(owner, bundle) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available assets'));
  END IF;
  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_listing', listing::text, 'market_listing', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
  VALUES (owner, 'listing', listing::text, 'held', operation) RETURNING id INTO hold;
  INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, inventory, p_quantity::numeric);
  INSERT INTO app.market_listing(id, seller_id, asset_definition_id, hold_id, quantity, remaining_quantity, total_price_coins, fee_coins, state, revision)
  VALUES (listing, p_actor, p_asset, hold, p_quantity::numeric, p_quantity::numeric, p_price::numeric, 0, 'listed', 1);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', listing));
END $$;

-- Ensure canceling a partially filled listing zeros remaining_quantity and works for deletion_pending accounts.
CREATE OR REPLACE FUNCTION app.cancel_listing(p_actor uuid, p_listing uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  listing app.market_listing;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_cancel', p_listing::text, '{}');
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state IN ('active', 'deletion_pending') FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;
  SELECT * INTO listing FROM app.market_listing WHERE id = p_listing AND seller_id = p_actor FOR NO KEY UPDATE;
  IF NOT FOUND OR listing.state <> 'listed' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing unavailable'));
  END IF;
  UPDATE app.asset_hold SET state = 'released' WHERE id = listing.hold_id;
  UPDATE app.market_listing SET state = 'canceled', remaining_quantity = 0, revision = revision + 1 WHERE id = p_listing;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_listing));
END $$;

-- Updated whole-lot buy_listing with seller-deducted 3% fee burn, immutable market_fill audit row, and Day-1 Buy-Only check
CREATE OR REPLACE FUNCTION app.buy_listing(p_actor uuid, p_listing uuid, p_revision text, p_price text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  listing app.market_listing;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  give jsonb;
  want jsonb;
  v_assessment jsonb;
  seller_restricted boolean;
  buyer_restricted boolean;
  unit_price numeric;
  fee_coins numeric;
  seller_net numeric;
  restriction_error text;
  operation uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  seller_coin_inv uuid;
  buyer_coin_inv uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy', p_listing::text, jsonb_build_object('revision', p_revision, 'price', p_price));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  SELECT * INTO listing FROM app.market_listing WHERE id = p_listing;
  IF NOT FOUND OR listing.seller_id = p_actor OR p_revision IS NULL OR p_price IS NULL
  OR p_revision !~ '^[1-9][0-9]{0,77}$' OR p_price !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing unavailable'));
  END IF;
  IF NOT app.lock_contact_pair(p_actor, listing.seller_id, true) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'market accounts unavailable'));
  END IF;
  SELECT * INTO STRICT listing FROM app.market_listing WHERE id = p_listing FOR NO KEY UPDATE;
  IF listing.state <> 'listed' OR listing.remaining_quantity <> listing.quantity OR listing.revision::text <> p_revision OR listing.total_price_coins::text <> p_price THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing terms or state changed'));
  END IF;
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key = 'coin' AND kind = 'coin';
  give := jsonb_build_array(jsonb_build_object('assetId', listing.asset_definition_id, 'quantity', listing.quantity::text));
  want := jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', listing.total_price_coins::text));
  v_assessment := app.assess_exchange(give, want);
  seller_restricted := app.account_trade_restricted(listing.seller_id);
  buyer_restricted := app.account_trade_restricted(p_actor);
  unit_price := div(listing.total_price_coins + listing.quantity - 1, listing.quantity);
  IF buyer_restricted THEN
    restriction_error := app.check_restricted_market_buy(p_actor, listing.asset_definition_id, unit_price, listing.total_price_coins, true);
    IF restriction_error IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
    END IF;
  END IF;
  fee_coins := app.marketplace_fee_coins(unit_price, listing.total_price_coins);
  seller_net := listing.total_price_coins - fee_coins;

  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = listing.seller_id AND state = 'active';
  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[listing.asset_definition_id, coin]);
  IF NOT app.bundle_available(seller_owner, give, listing.hold_id) OR NOT app.bundle_available(buyer_owner, want) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'market assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_purchase', p_listing::text, 'market_purchase', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  UPDATE app.asset_hold SET state = 'consumed' WHERE id = listing.hold_id;

  SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
  SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (operation, seller_asset_inv, 'debit', listing.quantity, 'exchange', p_listing::text),
    (operation, buyer_coin_inv, 'debit', listing.total_price_coins, 'exchange', p_listing::text),
    (operation, buyer_asset_inv, 'credit', listing.quantity, 'exchange', p_listing::text);
  IF seller_net > 0 THEN
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, seller_coin_inv, 'credit', seller_net, 'exchange', p_listing::text);
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.market_listing
  SET state = 'sold',
      remaining_quantity = 0,
      buyer_id = p_actor,
      settlement_operation_id = operation,
      paid_coins = total_price_coins,
      fee_coins = buy_listing.fee_coins,
      completed_at = clock_timestamp(),
      assessment = v_assessment || jsonb_build_object('senderRestricted', seller_restricted, 'recipientRestricted', buyer_restricted, 'feeCoins', buy_listing.fee_coins::text)
  WHERE id = p_listing;

  INSERT INTO app.market_fill(
    listing_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
    order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
  ) VALUES (
    p_listing, listing.seller_id, p_actor, listing.asset_definition_id, listing.quantity, unit_price,
    listing.total_price_coins, fee_coins, seller_net, operation, buyer_restricted, seller_restricted
  );

  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (listing.seller_id, 'market_sold', p_listing::text, 'Marketplace listing sold') ON CONFLICT DO NOTHING;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_listing, 'feeCoins', fee_coins::text));
END $$;

-- Partial-lot listing purchase (requires divisible exact unit price; enforces 3% fee burn and Day-1 Buy-Only bounds)
CREATE FUNCTION app.buy_listing_partial(p_actor uuid, p_listing uuid, p_quantity text, p_revision text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  listing app.market_listing;
  qty numeric;
  unit_price numeric;
  order_total numeric;
  fee_coins numeric;
  seller_net numeric;
  next_remaining numeric;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  buyer_coin_inv uuid;
  seller_coin_inv uuid;
  seller_restricted boolean;
  buyer_restricted boolean;
  restriction_error text;
  operation uuid;
  fill_id uuid := gen_random_uuid();
  v_assessment jsonb;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy_partial', p_listing::text, jsonb_build_object('quantity', p_quantity, 'revision', p_revision));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF p_quantity IS NULL OR p_revision IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' OR p_revision !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'invalid partial purchase terms'));
  END IF;
  qty := p_quantity::numeric;
  SELECT * INTO listing FROM app.market_listing WHERE id = p_listing;
  IF NOT FOUND OR listing.seller_id = p_actor THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing unavailable'));
  END IF;
  IF NOT app.lock_contact_pair(p_actor, listing.seller_id, true) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'market accounts unavailable'));
  END IF;
  SELECT * INTO STRICT listing FROM app.market_listing WHERE id = p_listing FOR NO KEY UPDATE;
  IF listing.state <> 'listed' OR listing.revision::text <> p_revision OR qty > listing.remaining_quantity THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing quantity or revision changed'));
  END IF;
  IF mod(listing.total_price_coins, listing.quantity) <> 0 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('listing', 'listing price is not evenly divisible for partial fills'));
  END IF;
  unit_price := div(listing.total_price_coins, listing.quantity);
  order_total := unit_price * qty;
  fee_coins := app.marketplace_fee_coins(unit_price, order_total);
  seller_net := order_total - fee_coins;

  seller_restricted := app.account_trade_restricted(listing.seller_id);
  buyer_restricted := app.account_trade_restricted(p_actor);
  IF buyer_restricted THEN
    restriction_error := app.check_restricted_market_buy(p_actor, listing.asset_definition_id, unit_price, order_total, true);
    IF restriction_error IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
    END IF;
  END IF;

  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = listing.seller_id AND state = 'active';
  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[listing.asset_definition_id, coin]);
  IF NOT app.bundle_available(seller_owner, jsonb_build_array(jsonb_build_object('assetId', listing.asset_definition_id, 'quantity', qty::text)), listing.hold_id)
  OR NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', order_total::text))) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'market assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_purchase', fill_id::text, 'market_fill', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;

  -- Consume or reduce the listing hold BEFORE debiting seller inventory so check_available_balance passes.
  next_remaining := listing.remaining_quantity - qty;
  IF next_remaining = 0 THEN
    UPDATE app.asset_hold SET state = 'consumed' WHERE id = listing.hold_id;
  ELSE
    UPDATE app.hold_line SET quantity = next_remaining WHERE hold_id = listing.hold_id;
  END IF;

  SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = listing.asset_definition_id;
  SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
  SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (operation, seller_asset_inv, 'debit', qty, 'exchange', fill_id::text),
    (operation, buyer_coin_inv, 'debit', order_total, 'exchange', fill_id::text),
    (operation, buyer_asset_inv, 'credit', qty, 'exchange', fill_id::text);
  IF seller_net > 0 THEN
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, seller_coin_inv, 'credit', seller_net, 'exchange', fill_id::text);
  END IF;

  IF next_remaining = 0 THEN
    v_assessment := app.assess_exchange(
      jsonb_build_array(jsonb_build_object('assetId', listing.asset_definition_id, 'quantity', listing.quantity::text)),
      jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', listing.total_price_coins::text))
    );
    UPDATE app.market_listing
    SET state = 'sold',
        remaining_quantity = 0,
        buyer_id = p_actor,
        settlement_operation_id = operation,
        paid_coins = total_price_coins,
        fee_coins = listing.fee_coins + buy_listing_partial.fee_coins,
        completed_at = clock_timestamp(),
        revision = revision + 1,
        assessment = v_assessment || jsonb_build_object('senderRestricted', seller_restricted, 'recipientRestricted', buyer_restricted, 'partialFillFinal', true)
    WHERE id = listing.id;
  ELSE
    UPDATE app.market_listing
    SET remaining_quantity = next_remaining,
        fee_coins = listing.fee_coins + buy_listing_partial.fee_coins,
        revision = revision + 1
    WHERE id = listing.id;
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  INSERT INTO app.market_fill(
    id, listing_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
    order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
  ) VALUES (
    fill_id, listing.id, listing.seller_id, p_actor, listing.asset_definition_id, qty, unit_price,
    order_total, fee_coins, seller_net, operation, buyer_restricted, seller_restricted
  );
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', fill_id, 'remainingQuantity', next_remaining::text, 'feeCoins', fee_coins::text));
END $$;

REVOKE ALL ON FUNCTION app.buy_listing_partial(uuid, uuid, text, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.buy_listing_partial(uuid, uuid, text, text, uuid) TO service_role;

-- Place Buy Order (escrows coins in asset_hold; Day-1 restricted buyers permitted within price band + 1,000/day cap)
CREATE FUNCTION app.place_buy_order(p_actor uuid, p_asset uuid, p_quantity text, p_unit_price text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  owner uuid;
  coin uuid;
  coin_inv uuid;
  qty numeric;
  unit_price numeric;
  escrow numeric;
  buyer_restricted boolean;
  restriction_error text;
  order_id uuid := gen_random_uuid();
  operation uuid;
  hold uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy_order_create', p_asset::text, jsonb_build_object('quantity', p_quantity, 'unitPrice', p_unit_price));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;
  IF p_quantity IS NULL OR p_unit_price IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' OR p_unit_price !~ '^[1-9][0-9]{0,77}$'
  OR NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = p_asset AND kind IN ('card', 'pack')) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'invalid buy order parameters'));
  END IF;
  qty := p_quantity::numeric;
  unit_price := p_unit_price::numeric;
  escrow := qty * unit_price;
  IF escrow >= power(10::numeric, 78) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'escrow exceeds precision'));
  END IF;

  buyer_restricted := app.account_trade_restricted(p_actor);
  IF buyer_restricted THEN
    restriction_error := app.check_restricted_market_buy(p_actor, p_asset, unit_price, escrow, false);
    IF restriction_error IS NOT NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', restriction_error));
    END IF;
  END IF;

  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  coin_inv := app.ensure_inventory(owner, coin);
  PERFORM id FROM app.inventory_asset WHERE id = coin_inv FOR NO KEY UPDATE;
  IF NOT app.bundle_available(owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', escrow::text))) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_buy_order', order_id::text, 'market_buy_order', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
  VALUES (owner, 'market_buy_order', order_id::text, 'held', operation) RETURNING id INTO hold;
  INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, coin_inv, escrow);
  INSERT INTO app.market_buy_order(id, buyer_id, asset_definition_id, hold_id, quantity, remaining_quantity, unit_price_coins, state, revision)
  VALUES (order_id, p_actor, p_asset, hold, qty, qty, unit_price, 'open', 1);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', order_id));
END $$;

-- Cancel Buy Order
CREATE FUNCTION app.cancel_buy_order(p_actor uuid, p_order uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  ord app.market_buy_order;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy_order_cancel', p_order::text, '{}'::jsonb);
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state IN ('active', 'deletion_pending') FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;
  SELECT * INTO ord FROM app.market_buy_order WHERE id = p_order AND buyer_id = p_actor FOR NO KEY UPDATE;
  IF NOT FOUND OR ord.state <> 'open' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'buy order unavailable'));
  END IF;
  UPDATE app.asset_hold SET state = 'released' WHERE id = ord.hold_id;
  UPDATE app.market_buy_order SET state = 'canceled', remaining_quantity = 0, revision = revision + 1, updated_at = clock_timestamp() WHERE id = ord.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', ord.id));
END $$;

-- Fill Buy Order (supports partial-lot fills; blocks restricted sellers and self-fills buyer_id <> seller_id)
CREATE FUNCTION app.fill_buy_order(p_actor uuid, p_order uuid, p_quantity text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  ord app.market_buy_order;
  qty numeric;
  order_total numeric;
  fee_coins numeric;
  seller_net numeric;
  seller_owner uuid;
  buyer_owner uuid;
  coin uuid;
  seller_asset_inv uuid;
  buyer_asset_inv uuid;
  buyer_coin_inv uuid;
  seller_coin_inv uuid;
  operation uuid;
  fill_id uuid := gen_random_uuid();
  next_remaining numeric;
  buyer_restricted boolean;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'market_buy_order_fill', p_order::text, jsonb_build_object('quantity', p_quantity));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF p_quantity IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('quantity', 'invalid fill quantity'));
  END IF;
  qty := p_quantity::numeric;
  SELECT * INTO ord FROM app.market_buy_order WHERE id = p_order;
  IF NOT FOUND OR ord.buyer_id = p_actor THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'buy order unavailable or self-fill blocked'));
  END IF;
  IF NOT app.lock_contact_pair(p_actor, ord.buyer_id, true) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'market accounts unavailable'));
  END IF;
  IF app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'marketplace selling unlocks at account maturity'));
  END IF;
  SELECT * INTO STRICT ord FROM app.market_buy_order WHERE id = p_order FOR NO KEY UPDATE;
  IF ord.state <> 'open' OR qty > ord.remaining_quantity THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'buy order quantity unavailable'));
  END IF;

  order_total := qty * ord.unit_price_coins;
  fee_coins := app.marketplace_fee_coins(ord.unit_price_coins, order_total);
  seller_net := order_total - fee_coins;
  buyer_restricted := app.account_trade_restricted(ord.buyer_id);

  SELECT id INTO STRICT seller_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT buyer_owner FROM app.asset_owner WHERE account_id = ord.buyer_id AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  PERFORM app.prepare_exchange_inventory(seller_owner, buyer_owner, ARRAY[ord.asset_definition_id, coin]);
  IF NOT app.bundle_available(seller_owner, jsonb_build_array(jsonb_build_object('assetId', ord.asset_definition_id, 'quantity', qty::text)))
  OR NOT app.bundle_available(buyer_owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', order_total::text)), ord.hold_id) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('market_purchase', fill_id::text, 'market_fill', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;

  -- Consume or reduce the buy order coin hold BEFORE debiting buyer coins so check_available_balance passes.
  next_remaining := ord.remaining_quantity - qty;
  IF next_remaining = 0 THEN
    UPDATE app.asset_hold SET state = 'consumed' WHERE id = ord.hold_id;
  ELSE
    UPDATE app.hold_line SET quantity = next_remaining * ord.unit_price_coins WHERE hold_id = ord.hold_id;
  END IF;

  SELECT id INTO STRICT seller_asset_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = ord.asset_definition_id;
  SELECT id INTO STRICT buyer_asset_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = ord.asset_definition_id;
  SELECT id INTO STRICT buyer_coin_inv FROM app.inventory_asset WHERE owner_id = buyer_owner AND asset_definition_id = coin;
  SELECT id INTO STRICT seller_coin_inv FROM app.inventory_asset WHERE owner_id = seller_owner AND asset_definition_id = coin;

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES
    (operation, seller_asset_inv, 'debit', qty, 'exchange', fill_id::text),
    (operation, buyer_coin_inv, 'debit', order_total, 'exchange', fill_id::text),
    (operation, buyer_asset_inv, 'credit', qty, 'exchange', fill_id::text);
  IF seller_net > 0 THEN
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, seller_coin_inv, 'credit', seller_net, 'exchange', fill_id::text);
  END IF;

  IF next_remaining = 0 THEN
    UPDATE app.market_buy_order SET remaining_quantity = 0, state = 'filled', revision = revision + 1, updated_at = clock_timestamp() WHERE id = ord.id;
  ELSE
    UPDATE app.market_buy_order SET remaining_quantity = next_remaining, revision = revision + 1, updated_at = clock_timestamp() WHERE id = ord.id;
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  INSERT INTO app.market_fill(
    id, buy_order_id, seller_id, buyer_id, asset_definition_id, quantity, unit_price_coins,
    order_total_coins, fee_coins, seller_net_coins, settlement_operation_id, buyer_restricted, seller_restricted
  ) VALUES (
    fill_id, ord.id, p_actor, ord.buyer_id, ord.asset_definition_id, qty, ord.unit_price_coins,
    order_total, fee_coins, seller_net, operation, buyer_restricted, false
  );
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', fill_id, 'remainingQuantity', next_remaining::text, 'feeCoins', fee_coins::text));
END $$;

REVOKE ALL ON FUNCTION app.place_buy_order(uuid, uuid, text, text, uuid),
  app.cancel_buy_order(uuid, uuid, uuid),
  app.fill_buy_order(uuid, uuid, text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.place_buy_order(uuid, uuid, text, text, uuid),
  app.cancel_buy_order(uuid, uuid, uuid),
  app.fill_buy_order(uuid, uuid, text, uuid) TO service_role;

-- Extend retirement deletion cleanup to include open market_buy_order holds.
CREATE OR REPLACE FUNCTION app.read_deletion_work(p_actor uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deletion work bounds'; END IF;
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_actor AND state = 'deletion_pending') OR app.accepted_deletion_intent(p_actor) IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'canonical deletion intent required';
  END IF;
  SELECT coalesce(jsonb_agg(jsonb_build_object('kind', work.kind, 'id', work.id) ORDER BY work.kind, work.id), '[]'::jsonb) INTO result FROM (
    SELECT * FROM (
      SELECT 'trade'::text kind, id FROM app.trade_offer WHERE state = 'offered' AND p_actor IN (sender_id, recipient_id)
      UNION ALL SELECT 'listing', id FROM app.market_listing WHERE state = 'listed' AND seller_id = p_actor
      UNION ALL SELECT 'buy_order', id FROM app.market_buy_order WHERE state = 'open' AND buyer_id = p_actor
      UNION ALL SELECT 'prediction', id FROM app.prediction_order WHERE state = 'open' AND account_id = p_actor
      UNION ALL SELECT 'queue', id FROM app.queue_entry WHERE state IN ('queued', 'claimed') AND account_id = p_actor
      UNION ALL SELECT 'invitation', id FROM app.invitation WHERE issuer_id = p_actor AND state = 'active'
      UNION ALL SELECT 'room', r.id FROM app.room r WHERE r.state IN ('lobby', 'countdown') AND (r.host_id = p_actor OR EXISTS (SELECT 1 FROM app.room_slot s WHERE s.room_id = r.id AND s.account_id = p_actor AND s.retired_at IS NULL))
      UNION ALL SELECT 'ai_slot', s.id FROM app.room_slot s JOIN app.room r ON r.id = s.room_id WHERE s.sponsor_id = p_actor AND s.controller_kind = 'ai' AND s.retired_at IS NULL AND r.state IN ('lobby', 'countdown') AND r.queue_claim_receipt_id IS NULL AND NOT EXISTS (SELECT 1 FROM app.ai_runner_binding b WHERE b.room_slot_id = s.id AND b.match_seat_id IS NOT NULL)
      UNION ALL SELECT 'ai_stop', b.id FROM app.ai_runner_binding b JOIN app.room_slot s ON s.id = b.room_slot_id JOIN app.room r ON r.id = s.room_id WHERE b.desired_state = 'running' AND p_actor IN (s.sponsor_id, r.host_id) AND (r.state = 'closed' OR b.match_seat_id IS NOT NULL) AND NOT EXISTS (SELECT 1 FROM app.match m WHERE (m.room_id = r.id OR m.id IN (SELECT match_id FROM app.match_seat WHERE id = b.match_seat_id)) AND m.state NOT IN ('completed', 'no_contest'))
      UNION ALL SELECT 'ante', a.id FROM app.ante_commitment a WHERE a.state = 'offered' AND EXISTS (SELECT 1 FROM app.match_seat s WHERE s.match_id = a.match_id AND p_actor IN (s.account_id, s.sponsor_id))
    ) eligible ORDER BY kind, id LIMIT p_limit
  ) work;
  RETURN result;
END $$;

CREATE OR REPLACE FUNCTION app.cancel_deletion_work(p_actor uuid, p_kind text, p_target uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  intent uuid; request uuid; basis text := ''; receipt app.command_receipt; action text; result jsonb;
  seat uuid; slot app.room_slot; lobby app.room; binding app.ai_runner_binding; actors uuid[]; stopped uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'deletion cleanup requires read committed retry'; END IF;
  IF p_kind IS NULL OR p_kind NOT IN ('trade', 'listing', 'buy_order', 'prediction', 'queue', 'invitation', 'room', 'ai_slot', 'ai_stop', 'ante') OR p_target IS NULL OR p_target = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deletion cleanup identity';
  END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'deletion_pending' FOR KEY SHARE;
  intent := app.accepted_deletion_intent(p_actor);
  IF NOT FOUND OR intent IS NULL THEN RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'canonical pending deletion required'; END IF;
  IF p_kind = 'room' THEN SELECT revision::text INTO basis FROM app.room WHERE id = p_target;
  ELSIF p_kind = 'ai_slot' THEN SELECT r.revision::text INTO basis FROM app.room_slot s JOIN app.room r ON r.id = s.room_id WHERE s.id = p_target;
  ELSIF p_kind = 'ai_stop' THEN SELECT binding_epoch::text INTO basis FROM app.ai_runner_binding WHERE id = p_target;
  ELSIF p_kind = 'ante' THEN SELECT terms_revision::text INTO basis FROM app.ante_commitment WHERE id = p_target; END IF;
  request := substr(encode(sha256(convert_to('spellwake-deletion-cleanup-v2:' || intent::text || ':' || p_kind || ':' || p_target::text || ':' || coalesce(basis, ''), 'UTF8')), 'hex'), 1, 32)::uuid;
  receipt := app.begin_account_command(p_actor, request, 'deletion_cleanup_v2', p_target::text, jsonb_build_object('intentId', intent, 'kind', p_kind, 'basis', basis));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  UPDATE app.command_receipt SET normalized_source = jsonb_build_object('version', 'deletion-cleanup-v2', 'intentId', intent, 'kind', p_kind, 'targetId', p_target, 'basis', basis) WHERE id = receipt.id;
  IF p_kind = 'trade' THEN
    SELECT CASE WHEN sender_id = p_actor THEN 'cancel' ELSE 'reject' END INTO action FROM app.trade_offer WHERE id = p_target AND p_actor IN (sender_id, recipient_id);
    IF action IS NOT NULL THEN result := app.respond_trade(p_actor, p_target, action, request); END IF;
  ELSIF p_kind = 'listing' THEN
    IF EXISTS (SELECT 1 FROM app.market_listing WHERE id = p_target AND seller_id = p_actor) THEN result := app.cancel_listing(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'buy_order' THEN
    IF EXISTS (SELECT 1 FROM app.market_buy_order WHERE id = p_target AND buyer_id = p_actor) THEN result := app.cancel_buy_order(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'prediction' THEN
    IF EXISTS (SELECT 1 FROM app.prediction_order WHERE id = p_target AND account_id = p_actor) THEN result := app.cancel_prediction_order(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'queue' THEN
    IF EXISTS (SELECT 1 FROM app.queue_entry WHERE id = p_target AND account_id = p_actor) THEN result := app.cancel_matchmaking_claim(p_actor, p_target, request, NULL, NULL); END IF;
  ELSIF p_kind = 'invitation' THEN
    IF EXISTS (SELECT 1 FROM app.invitation WHERE id = p_target AND issuer_id = p_actor) THEN result := app.revoke_room_invitation(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'room' THEN
    result := app.leave_room(p_actor, p_target, basis::numeric, request);
  ELSIF p_kind = 'ai_slot' THEN
    IF EXISTS (SELECT 1 FROM app.room_slot WHERE id = p_target AND sponsor_id = p_actor) THEN result := app.remove_ai_slot(p_actor, p_target, basis::numeric, request); END IF;
  ELSIF p_kind = 'ante' THEN
    SELECT id INTO seat FROM app.match_seat WHERE match_id = (SELECT match_id FROM app.ante_commitment WHERE id = p_target) AND p_actor IN (account_id, sponsor_id) ORDER BY id LIMIT 1;
    IF seat IS NOT NULL THEN result := app.cancel_ante(p_target, seat, basis::numeric, request); END IF;
  ELSE
    SELECT * INTO binding FROM app.ai_runner_binding WHERE id = p_target;
    SELECT * INTO slot FROM app.room_slot WHERE id = binding.room_slot_id;
    SELECT * INTO lobby FROM app.room WHERE id = slot.room_id;
    actors := ARRAY[p_actor, slot.sponsor_id, lobby.host_id];
    PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
    SELECT * INTO lobby FROM app.room WHERE id = slot.room_id FOR NO KEY UPDATE;
    SELECT * INTO binding FROM app.ai_runner_binding WHERE id = p_target FOR NO KEY UPDATE;
    IF binding.room_slot_id IS DISTINCT FROM slot.id OR NOT EXISTS (SELECT 1 FROM app.room_slot s WHERE s.id = slot.id AND s.room_id = lobby.id AND s.sponsor_id IS NOT DISTINCT FROM slot.sponsor_id) OR NOT (lobby.host_id = ANY(actors)) THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'cleanup controller parents changed before fence';
    END IF;
    PERFORM id FROM app.match WHERE room_id = lobby.id OR id IN (SELECT match_id FROM app.match_seat WHERE id = binding.match_seat_id) ORDER BY id FOR SHARE;
    IF p_actor IN (slot.sponsor_id, lobby.host_id) AND binding.binding_epoch::text = basis AND (lobby.state = 'closed' OR binding.match_seat_id IS NOT NULL) AND NOT EXISTS (SELECT 1 FROM app.match m WHERE (m.room_id = lobby.id OR m.id IN (SELECT match_id FROM app.match_seat WHERE id = binding.match_seat_id)) AND m.state NOT IN ('completed', 'no_contest')) THEN
      stopped := app.request_ai_stop(binding.id, receipt.id);
      result := jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', binding.id, 'stopId', stopped, 'disposition', 'stop requested'));
    END IF;
  END IF;
  IF result IS NULL THEN RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'deletion work unavailable'; END IF;
  RETURN app.finish_account_command(receipt.id, result->>'status' = 'success', result->'data');
END $$;

-- ---------------------------------------------------------------------------
-- 5. Direct Trade Hardening (trade_offer & trade_session):
--    Block trade_restricted accounts AND reject overlapping asset IDs.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.create_trade(p_actor uuid, p_recipient uuid, p_give jsonb, p_want jsonb, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  give_assets uuid[];
  want_assets uuid[];
  assets uuid[];
  owner uuid;
  other_owner uuid;
  offer uuid := gen_random_uuid();
  hold uuid;
  operation uuid;
  line jsonb;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'trade_create', p_recipient::text, jsonb_build_object('give', p_give, 'request', p_want));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF NOT app.lock_active_contact_accounts(p_actor, p_recipient) OR NOT app.contact_allowed(p_actor, p_recipient) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('contact', 'trade contact unavailable'));
  END IF;
  IF app.account_trade_restricted(p_actor) OR app.account_trade_restricted(p_recipient) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'direct trades unlock at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  BEGIN
    give_assets := app.bundle_asset_ids(p_give);
    want_assets := app.bundle_asset_ids(p_want);
    assets := give_assets || want_assets;
  EXCEPTION WHEN invalid_parameter_value OR invalid_text_representation THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'invalid trade bundle'));
  END;
  IF give_assets && want_assets THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'direct trade bundles cannot contain the same asset on both sides'));
  END IF;
  IF cardinality(assets) = 0 OR EXISTS (SELECT 1 FROM unnest(assets) a WHERE NOT EXISTS (SELECT 1 FROM app.asset_definition d WHERE d.id = a)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'trade assets unavailable'));
  END IF;
  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT other_owner FROM app.asset_owner WHERE account_id = p_recipient AND state = 'active';
  PERFORM app.prepare_exchange_inventory(owner, other_owner, assets);
  IF NOT app.bundle_available(owner, p_give) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available offered assets'));
  END IF;
  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('trade_offer', offer::text, 'trade_offer', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
  VALUES (owner, 'trade', offer::text, 'held', operation) RETURNING id INTO hold;
  INSERT INTO app.trade_offer(id, sender_id, recipient_id, sender_hold_id, terms_revision, state, created_at)
  VALUES (offer, p_actor, p_recipient, hold, 1, 'offered', clock_timestamp());
  INSERT INTO app.trade_line(trade_id, asset_definition_id, side, quantity)
  SELECT offer, (e->>'assetId')::uuid, 'give', (e->>'quantity')::numeric FROM jsonb_array_elements(p_give) e
  UNION ALL SELECT offer, (e->>'assetId')::uuid, 'request', (e->>'quantity')::numeric FROM jsonb_array_elements(p_want) e;
  FOR line IN SELECT value FROM jsonb_array_elements(p_give) LOOP
    INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity)
    SELECT hold, id, (line->>'quantity')::numeric FROM app.inventory_asset
    WHERE owner_id = owner AND asset_definition_id = (line->>'assetId')::uuid;
  END LOOP;
  UPDATE app.trade_offer SET sealed_at = clock_timestamp() WHERE id = offer;
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (p_recipient, 'trade_offer', offer::text, 'Trade offer received') ON CONFLICT DO NOTHING;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', offer));
END $$;

CREATE OR REPLACE FUNCTION app.respond_trade(p_actor uuid, p_trade uuid, p_action text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  offer app.trade_offer;
  peer uuid;
  left_owner uuid;
  right_owner uuid;
  give jsonb;
  want jsonb;
  give_assets uuid[];
  want_assets uuid[];
  v_assessment jsonb;
  sender_restricted boolean;
  recipient_restricted boolean;
  operation uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'trade_response', p_trade::text, jsonb_build_object('action', p_action));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  SELECT * INTO offer FROM app.trade_offer WHERE id = p_trade AND p_actor IN (sender_id, recipient_id);
  IF NOT FOUND OR p_action IS NULL OR p_action NOT IN ('accept', 'reject', 'cancel')
  OR (p_action = 'cancel' AND offer.sender_id <> p_actor) OR (p_action IN ('accept', 'reject') AND offer.recipient_id <> p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('trade', 'trade action unavailable'));
  END IF;
  peer := CASE WHEN offer.sender_id = p_actor THEN offer.recipient_id ELSE offer.sender_id END;
  IF NOT app.lock_contact_pair(p_actor, peer, p_action = 'accept', p_action <> 'accept') OR (p_action = 'accept' AND app.contact_blocked(p_actor, peer)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('contact', 'trade contact unavailable'));
  END IF;
  SELECT * INTO STRICT offer FROM app.trade_offer WHERE id = p_trade FOR NO KEY UPDATE;
  IF offer.state <> 'offered' OR offer.sealed_at IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('trade', 'trade is already terminal'));
  END IF;
  IF p_action <> 'accept' THEN
    UPDATE app.asset_hold SET state = 'released' WHERE id = offer.sender_hold_id;
    UPDATE app.trade_offer SET state = CASE WHEN p_action = 'cancel' THEN 'canceled' ELSE 'rejected' END WHERE id = p_trade;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_trade));
  END IF;

  sender_restricted := app.account_trade_restricted(offer.sender_id);
  recipient_restricted := app.account_trade_restricted(offer.recipient_id);
  IF sender_restricted OR recipient_restricted THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'direct trades unlock at account maturity'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object('assetId', asset_definition_id, 'quantity', quantity::text) ORDER BY asset_definition_id), '[]')
  INTO give FROM app.trade_line WHERE trade_id = p_trade AND side = 'give';
  SELECT coalesce(jsonb_agg(jsonb_build_object('assetId', asset_definition_id, 'quantity', quantity::text) ORDER BY asset_definition_id), '[]')
  INTO want FROM app.trade_line WHERE trade_id = p_trade AND side = 'request';
  give_assets := app.bundle_asset_ids(give);
  want_assets := app.bundle_asset_ids(want);
  IF give_assets && want_assets THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'direct trade bundles cannot contain the same asset on both sides'));
  END IF;

  v_assessment := app.assess_exchange(give, want);
  SELECT id INTO STRICT left_owner FROM app.asset_owner WHERE account_id = offer.sender_id AND state = 'active';
  SELECT id INTO STRICT right_owner FROM app.asset_owner WHERE account_id = offer.recipient_id AND state = 'active';
  PERFORM app.prepare_exchange_inventory(left_owner, right_owner, give_assets || want_assets);
  IF NOT app.bundle_available(left_owner, give, offer.sender_hold_id) OR NOT app.bundle_available(right_owner, want) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'trade assets no longer available'));
  END IF;
  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('trade_settlement', p_trade::text, 'trade_settlement', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  UPDATE app.asset_hold SET state = 'consumed' WHERE id = offer.sender_hold_id;
  PERFORM app.apply_exchange(left_owner, right_owner, give, want, operation, p_trade::text);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.trade_offer
  SET state = 'accepted',
      settlement_operation_id = operation,
      assessment = v_assessment || jsonb_build_object('senderRestricted', sender_restricted, 'recipientRestricted', recipient_restricted)
  WHERE id = p_trade;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (offer.sender_id, 'trade_accepted', p_trade::text, 'Trade accepted') ON CONFLICT DO NOTHING;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_trade));
END $$;

CREATE OR REPLACE FUNCTION app.confirm_trade_session(p_session uuid, p_expected_revision bigint) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  sess app.trade_session;
  peer uuid;
  next_init_conf boolean;
  next_cp_conf boolean;
  init_bundle jsonb;
  cp_bundle jsonb;
  init_assets uuid[];
  cp_assets uuid[];
  init_owner uuid;
  cp_owner uuid;
  v_assessment jsonb;
  init_restricted boolean;
  cp_restricted boolean;
  operation uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO sess FROM app.trade_session WHERE id = p_session AND actor IN (initiator_id, counterparty_id);
  IF sess.id IS NULL OR sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  peer := CASE WHEN sess.initiator_id = actor THEN sess.counterparty_id ELSE sess.initiator_id END;
  IF NOT app.lock_contact_pair(actor, peer, true, false) OR app.contact_blocked(actor, peer) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('contact', 'trade contact unavailable'));
  END IF;
  SELECT * INTO sess FROM app.trade_session WHERE id = p_session FOR UPDATE;
  IF sess.id IS NULL OR sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  IF sess.revision <> p_expected_revision THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('revision', 'conflict'));
  END IF;
  IF NOT (sess.initiator_ready AND sess.counterparty_ready) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ready', 'both_parties_required'));
  END IF;

  init_restricted := app.account_trade_restricted(sess.initiator_id);
  cp_restricted := app.account_trade_restricted(sess.counterparty_id);
  IF init_restricted OR cp_restricted THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('restriction', 'direct trades unlock at account maturity'));
  END IF;

  next_init_conf := sess.initiator_confirmed OR (actor = sess.initiator_id);
  next_cp_conf := sess.counterparty_confirmed OR (actor = sess.counterparty_id);
  IF NOT (next_init_conf AND next_cp_conf) THEN
    UPDATE app.trade_session
    SET initiator_confirmed = next_init_conf, counterparty_confirmed = next_cp_conf, revision = revision + 1, updated_at = statement_timestamp()
    WHERE id = p_session RETURNING * INTO sess;
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
  END IF;

  init_bundle := app.trade_session_bundle(p_session, sess.initiator_id, sess.initiator_coins);
  cp_bundle := app.trade_session_bundle(p_session, sess.counterparty_id, sess.counterparty_coins);
  IF jsonb_array_length(init_bundle) = 0 AND jsonb_array_length(cp_bundle) = 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('offer', 'empty'));
  END IF;

  init_assets := app.bundle_asset_ids(init_bundle);
  cp_assets := app.bundle_asset_ids(cp_bundle);
  IF init_assets && cp_assets THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('assets', 'direct trade bundles cannot contain the same asset on both sides'));
  END IF;

  v_assessment := app.assess_exchange(init_bundle, cp_bundle);
  SELECT id INTO init_owner FROM app.asset_owner WHERE account_id = sess.initiator_id AND state = 'active';
  SELECT id INTO cp_owner FROM app.asset_owner WHERE account_id = sess.counterparty_id AND state = 'active';
  IF init_owner IS NULL OR cp_owner IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  PERFORM app.prepare_exchange_inventory(init_owner, cp_owner, init_assets || cp_assets);
  IF (jsonb_array_length(init_bundle) > 0 AND NOT app.bundle_available(init_owner, init_bundle))
  OR (jsonb_array_length(cp_bundle) > 0 AND NOT app.bundle_available(cp_owner, cp_bundle)) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('assets', 'trade assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('trade_settlement', p_session::text, 'trade_session_settlement', actor, clock_timestamp(), 'pending')
  RETURNING id INTO operation;
  PERFORM app.apply_exchange(init_owner, cp_owner, init_bundle, cp_bundle, operation, p_session::text);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.trade_session
  SET initiator_confirmed = true, counterparty_confirmed = true, state = 'completed', settlement_operation_id = operation,
      assessment = v_assessment || jsonb_build_object('initiatorRestricted', init_restricted, 'counterpartyRestricted', cp_restricted),
      revision = revision + 1, updated_at = statement_timestamp()
  WHERE id = p_session RETURNING * INTO sess;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (sess.initiator_id, 'trade_accepted', p_session::text, 'Trade completed'),
         (sess.counterparty_id, 'trade_accepted', p_session::text, 'Trade completed')
  ON CONFLICT DO NOTHING;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
END $$;

-- ---------------------------------------------------------------------------
-- 6. Ante Hardening (Human-vs-Human & AI Ante)
-- ---------------------------------------------------------------------------
-- Separate Free/Patreon-identical AI Ante daily counter (600 coins/day, 3 matches/day)
CREATE TABLE app.ai_win_bucket (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  utc_day text NOT NULL CHECK (utc_day ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'),
  won_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (won_coins >= 0 AND won_coins <= 600 AND scale(won_coins) = 0),
  matches_played integer NOT NULL DEFAULT 0 CHECK (matches_played BETWEEN 0 AND 3),
  revision numeric(78,0) NOT NULL DEFAULT 0 CHECK (revision >= 0 AND scale(revision) = 0),
  UNIQUE (account_id, utc_day)
);

ALTER TABLE app.ai_win_bucket ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_win_bucket FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.ai_win_bucket FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.ai_win_bucket TO service_role, authenticated;
CREATE POLICY own_ai_win_bucket_read ON app.ai_win_bucket
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

CREATE OR REPLACE FUNCTION app.accept_ante_terms(p_commitment uuid, p_seat uuid, p_expected numeric, p_hash text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  c app.ante_commitment;
  m app.match;
  seat app.match_seat;
  receipt app.command_receipt;
  actors uuid[];
  accepted_ids uuid[];
  fingerprint text;
  seat_count bigint;
  stakes_count bigint;
  ai_seat_count bigint;
  stake app.ante_stake;
  own_value app.exact_value;
  assessment jsonb;
  bundle jsonb;
  all_assets uuid[];
  coin uuid;
  policy uuid;
  values_source jsonb;
  operation uuid;
  failure jsonb;
  rejected boolean := false;
  day_key text;
  format_key text;
  human_ante_coins numeric;
  ai_ante_coins numeric;
  human_account_id uuid;
  ai_bucket app.ai_win_bucket;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante acceptance requires read committed retry';
  END IF;
  IF p_commitment IS NULL OR p_seat IS NULL OR p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
  OR p_expected IS NULL OR p_expected::text !~ '^(0|[1-9][0-9]{0,77})$' OR p_hash IS NULL OR p_hash !~ '^[0-9a-f]{64}$' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid ante acceptance source';
  END IF;
  fingerprint := app.auth_json_hash(jsonb_build_object('commitment', p_commitment, 'seat', p_seat, 'basis', p_expected::text, 'termsHash', p_hash));
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES ('ante-seat:' || p_seat::text, 'ante_accept_v1', p_commitment::text, p_request::text, fingerprint, 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'ante-seat:' || p_seat::text AND scope = 'ante_accept_v1' AND request_ref = p_request::text FOR UPDATE;
    IF receipt.payload_hash <> fingerprint OR receipt.target_ref <> p_commitment::text THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ante acceptance source terms changed';
    END IF;
    IF receipt.state = 'pending' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante acceptance pending'; END IF;
    RETURN receipt.response_payload;
  END IF;

  SELECT * INTO c FROM app.ante_commitment WHERE id = p_commitment;
  SELECT array_agg(DISTINCT id ORDER BY id) INTO actors FROM (
    SELECT account_id id FROM app.match_seat WHERE match_id = c.match_id AND account_id IS NOT NULL
    UNION SELECT sponsor_id FROM app.match_seat WHERE match_id = c.match_id AND sponsor_id IS NOT NULL
  ) participants;
  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
  SELECT * INTO m FROM app.match WHERE id = c.match_id FOR NO KEY UPDATE;
  SELECT * INTO c FROM app.ante_commitment WHERE id = p_commitment FOR NO KEY UPDATE;
  SELECT * INTO seat FROM app.match_seat WHERE id = p_seat AND match_id = m.id;
  IF c.id IS NULL OR seat.id IS NULL OR c.state <> 'offered' OR c.terms IS NULL OR c.terms_revision <> p_expected OR c.terms_hash <> p_hash OR m.state <> 'ready'
  OR NOT EXISTS (SELECT 1 FROM app.game WHERE id = m.reserved_game_id AND game_index = 0 AND state = 'reserved')
  OR EXISTS (SELECT 1 FROM unnest(actors) a WHERE NOT EXISTS (SELECT 1 FROM app.account WHERE id = a AND state = 'active')) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('terms', 'unavailable or stale ante agreement'));
  END IF;

  SELECT count(*) INTO seat_count FROM app.match_seat WHERE match_id = m.id;
  SELECT array_agg(id ORDER BY id) INTO accepted_ids FROM (SELECT DISTINCT unnest(c.accepted_seat_ids || ARRAY[p_seat]) id) accepted;
  IF cardinality(accepted_ids) <> seat_count THEN
    UPDATE app.ante_commitment SET accepted_seat_ids = accepted_ids WHERE id = c.id;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', c.id, 'state', 'offered', 'termsRevision', c.terms_revision::text));
  END IF;

  BEGIN
    SELECT count(*) INTO stakes_count FROM app.ante_stake WHERE commitment_id = c.id;
    -- All Ante (Human and AI) requires mature accounts and every seat staking positively (no own_turns floor).
    IF stakes_count > 0 THEN
      IF stakes_count <> seat_count THEN
        failure := jsonb_build_object('stakes', 'every seat must provide a positive ante stake');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      IF EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind = 'human' AND ms.account_id IS NOT NULL
          AND app.account_trade_restricted(ms.account_id)
      ) THEN
        failure := jsonb_build_object('restriction', 'ante unlocks at account maturity (7 days and 25 real matchmade PvP games)');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      -- Disable Ante on rooms using shared host lent decks or custom cards.
      IF m.room_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM app.room r
        WHERE r.id = m.room_id AND (coalesce(r.share_host_decks, false) OR coalesce(r.allow_custom_cards, false))
      ) THEN
        failure := jsonb_build_object('decks', 'ante is disabled when lent host decks or custom cards are enabled');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
    END IF;

    policy := app.lock_valuation_catalogue(false);
    SELECT array_agg(DISTINCT i.asset_definition_id ORDER BY i.asset_definition_id) INTO all_assets
    FROM app.ante_stake s JOIN app.hold_line l ON l.hold_id = s.hold_id JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    WHERE s.commitment_id = c.id;
    PERFORM app.lock_assessment_products(coalesce(all_assets, '{}'::uuid[]));

    FOR stake IN SELECT * FROM app.ante_stake WHERE commitment_id = c.id ORDER BY match_seat_id FOR NO KEY UPDATE LOOP
      IF stake.funding_kind = 'owned_assets' THEN
        IF NOT EXISTS (SELECT 1 FROM app.asset_hold WHERE id = stake.hold_id AND state = 'held' FOR SHARE) THEN
          failure := jsonb_build_object('assets', 'ante reservation unavailable');
          RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
        END IF;
        SELECT jsonb_agg(jsonb_build_object('assetId', i.asset_definition_id, 'quantity', l.quantity::text) ORDER BY i.asset_definition_id)
        INTO bundle FROM app.hold_line l JOIN app.inventory_asset i ON i.id = l.inventory_asset_id WHERE l.hold_id = stake.hold_id;
      ELSE
        SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key = 'coin';
        bundle := jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', stake.estimated_value_coins::text));
      END IF;
      assessment := app.assess_bundle(bundle);
      own_value := app.value_make((assessment->'total'->>'numerator')::numeric, (assessment->'total'->>'denominator')::numeric);
      UPDATE app.ante_stake
      SET value_numerator = own_value.numerator, value_denominator = own_value.denominator,
          estimated_value_coins = div(own_value.numerator + own_value.denominator - 1, own_value.denominator),
          valuation_policy_id = policy, bundle_assessment = assessment
      WHERE id = stake.id;
    END LOOP;

    day_key := to_char(m.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD');

    -- AI Ante hardening: 1v1 fair formats, pinned ai_tier='normal', exact 1:1 coin match <= 200,
    -- and Free/Patreon-identical 600 coins/day + 3 matches/day counter.
    SELECT count(*) INTO ai_seat_count FROM app.match_seat WHERE match_id = m.id AND controller_kind = 'ai';
    IF stakes_count > 0 AND ai_seat_count > 0 THEN
      SELECT lower(f.key) INTO format_key FROM app.format f WHERE f.id = m.format_id;
      IF seat_count <> 2 OR ai_seat_count <> 1 OR format_key NOT IN ('standard', 'pioneer', 'pauper', 'modern') THEN
        failure := jsonb_build_object('aiAnte', 'AI ante requires a 1v1 match in Standard, Pioneer, Pauper, or Modern');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      IF EXISTS (SELECT 1 FROM app.match_seat WHERE match_id = m.id AND controller_kind = 'ai' AND ai_tier <> 'normal') THEN
        failure := jsonb_build_object('aiAnte', 'AI ante is pinned to normal competitive AI tier');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      IF EXISTS (
        SELECT 1 FROM app.match_seat ms
        JOIN app.deck_revision dr ON dr.id = ms.source_revision_id
        JOIN app.deck d ON d.id = dr.deck_id
        WHERE ms.match_id = m.id AND ms.controller_kind = 'ai' AND d.source_kind <> 'system_pool'
      ) THEN
        failure := jsonb_build_object('aiAnte', 'AI ante requires randomized hidden system_pool decks');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      SELECT s.estimated_value_coins, ms.account_id INTO human_ante_coins, human_account_id
      FROM app.ante_stake s JOIN app.match_seat ms ON ms.id = s.match_seat_id
      WHERE s.commitment_id = c.id AND ms.controller_kind = 'human';
      SELECT s.estimated_value_coins INTO ai_ante_coins
      FROM app.ante_stake s JOIN app.match_seat ms ON ms.id = s.match_seat_id
      WHERE s.commitment_id = c.id AND ms.controller_kind = 'ai';
      IF human_ante_coins IS NULL OR ai_ante_coins IS NULL OR human_ante_coins <> ai_ante_coins OR human_ante_coins > 200 THEN
        failure := jsonb_build_object('aiAnte', 'AI ante requires an exact 1:1 coin stake up to 200 coins');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      -- Enforce coin-only human stake on AI Ante (prevents bulk-card-to-coin liquidation).
      IF EXISTS (
        SELECT 1 FROM app.ante_stake s
        JOIN app.match_seat ms ON ms.id = s.match_seat_id
        WHERE s.commitment_id = c.id AND ms.controller_kind = 'human'
          AND (
            s.funding_kind <> 'owned_assets'
            OR (SELECT count(*) FROM app.hold_line hl WHERE hl.hold_id = s.hold_id) <> 1
            OR NOT EXISTS (
              SELECT 1 FROM app.hold_line hl
              JOIN app.inventory_asset ia ON ia.id = hl.inventory_asset_id
              JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
              WHERE hl.hold_id = s.hold_id
                AND ad.kind = 'coin' AND ad.currency_key = 'coin'
                AND hl.quantity = ai_ante_coins
            )
          )
      ) THEN
        failure := jsonb_build_object('aiAnte', 'AI ante human stake must be coins only matching the exact AI coin stake');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      INSERT INTO app.ai_win_bucket(account_id, utc_day, won_coins, matches_played, revision)
      VALUES (human_account_id, day_key, 0, 0, 0) ON CONFLICT (account_id, utc_day) DO NOTHING;
      SELECT * INTO STRICT ai_bucket FROM app.ai_win_bucket
      WHERE account_id = human_account_id AND utc_day = day_key FOR NO KEY UPDATE;
      IF ai_bucket.matches_played >= 3 OR ai_bucket.won_coins + ai_ante_coins > 600 THEN
        failure := jsonb_build_object('aiAnte', 'AI ante daily limit reached (max 3 matches and 600 coins per UTC day)');
        RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
      END IF;
      UPDATE app.ai_win_bucket SET matches_played = matches_played + 1, revision = revision + 1 WHERE id = ai_bucket.id;
    END IF;

    IF EXISTS (
      SELECT 1 FROM app.ai_loss_exposure x JOIN app.ai_loss_bucket b ON b.id = x.bucket_id
      WHERE x.commitment_id = c.id
        AND (x.state <> 'reserved' OR b.utc_day <> day_key OR x.reserved_coins <> (SELECT coalesce(sum(s.estimated_value_coins), 0) FROM app.ante_stake s WHERE s.ai_exposure_id = x.id))
    ) THEN
      failure := jsonb_build_object('allowance', 'AI exposure differs from accepted start-day stakes');
      RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
    END IF;
    IF app.ante_terms_manifest(c.id) IS DISTINCT FROM c.terms THEN
      failure := jsonb_build_object('terms', 'ante asset sources changed');
      RAISE EXCEPTION USING ERRCODE = 'SW002', MESSAGE = 'ante agreement rejected';
    END IF;

    SELECT jsonb_build_object('version', 'ante-valuations-v1', 'stakes', coalesce(jsonb_agg(jsonb_build_object('seatId', s.match_seat_id, 'assessment', s.bundle_assessment) ORDER BY s.match_seat_id), '[]'::jsonb))
    INTO values_source FROM app.ante_stake s WHERE commitment_id = c.id;
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, created_at, state)
    VALUES ('ante_commit', c.id::text, 'ante_commit_v1', clock_timestamp(), 'pending') RETURNING id INTO operation;
    UPDATE app.ante_commitment
    SET state = CASE WHEN stakes_count = 0 THEN 'canceled' ELSE 'committed' END,
        accepted_seat_ids = accepted_ids, accepted_at = clock_timestamp(), start_day_utc = day_key,
        valuation_snapshot = values_source, valuation_evidence_ref = 'sha256:' || app.auth_json_hash(values_source),
        reservation_operation_id = operation
    WHERE id = c.id;
    IF stakes_count = 0 THEN
      UPDATE app.ai_loss_exposure SET state = 'released', loss_coins = 0 WHERE commitment_id = c.id AND state = 'reserved';
    END IF;
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  EXCEPTION WHEN SQLSTATE 'SW002' THEN rejected := true;
  END;
  IF rejected THEN RETURN app.finish_account_command(receipt.id, false, failure); END IF;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', c.id, 'state', CASE WHEN stakes_count = 0 THEN 'canceled' ELSE 'committed' END, 'termsRevision', c.terms_revision::text));
END $$;

-- Update settle_ante to increment app.ai_win_bucket.won_coins whenever a human wins an AI Ante payout.
CREATE OR REPLACE FUNCTION app.settle_ante(p_commitment uuid, p_result uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  c app.ante_commitment;
  r app.match_result;
  receipt app.command_receipt;
  actors uuid[];
  assets uuid[];
  seed text;
  allocation jsonb;
  item jsonb;
  source_stake app.ante_stake;
  recipient app.match_seat;
  exposure app.ai_loss_exposure;
  operation uuid;
  owner uuid;
  source_owner uuid;
  source_inventory uuid;
  target_inventory uuid;
  asset uuid;
  quantity numeric;
  loss numeric;
  classification text;
  source_ref text;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante settlement requires read committed retry';
  END IF;
  IF p_commitment IS NULL OR p_result IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'ante settlement source required';
  END IF;
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES ('ante-settlement:' || p_commitment::text, 'ante_settlement_v1', p_result::text, p_commitment::text, app.auth_json_hash(jsonb_build_object('commitment', p_commitment, 'result', p_result)), 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'ante-settlement:' || p_commitment::text AND scope = 'ante_settlement_v1' AND request_ref = p_commitment::text FOR UPDATE;
    IF receipt.target_ref <> p_result::text THEN RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ante settlement source was retargeted'; END IF;
    IF receipt.state = 'pending' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante settlement pending'; END IF;
    RETURN receipt.response_payload;
  END IF;
  SELECT * INTO c FROM app.ante_commitment WHERE id = p_commitment;
  SELECT array_agg(DISTINCT id ORDER BY id) INTO actors FROM (
    SELECT account_id id FROM app.match_seat WHERE match_id = c.match_id AND account_id IS NOT NULL
    UNION SELECT sponsor_id FROM app.match_seat WHERE match_id = c.match_id AND sponsor_id IS NOT NULL
  ) participants;
  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
  PERFORM id FROM app.match WHERE id = c.match_id FOR NO KEY UPDATE;
  SELECT * INTO c FROM app.ante_commitment WHERE id = p_commitment FOR NO KEY UPDATE;
  SELECT * INTO r FROM app.match_result WHERE id = p_result FOR SHARE;
  IF c.id IS NULL OR c.state <> 'committed' OR c.terms IS NULL OR r.id IS NULL OR r.match_id <> c.match_id OR r.winner_seat_ids IS NULL
  OR EXISTS (SELECT 1 FROM unnest(actors) a WHERE NOT EXISTS (SELECT 1 FROM app.account WHERE id = a AND state IN ('active', 'deletion_pending'))) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ante settlement requires committed funding and its terminal match source';
  END IF;
  PERFORM app.check_ante_source(c.id);
  seed := encode(sha256(convert_to(gen_random_uuid()::text || ':' || gen_random_uuid()::text, 'UTF8')), 'hex');
  allocation := app.build_ante_allocation(c.id, r.id, seed);
  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, created_at, state)
  VALUES (CASE WHEN r.outcome = 'win' THEN 'ante_settlement' ELSE 'ante_refund' END, c.id::text, 'ante_settlement_v1', clock_timestamp(), 'pending')
  RETURNING id INTO operation;
  FOR item IN SELECT value FROM jsonb_array_elements(allocation->'allocations') WHERE value->>'classification' IN ('transfer', 'ai_issue') ORDER BY value->>'sourceAssetId', value->>'recipientSeatId' LOOP
    SELECT * INTO STRICT recipient FROM app.match_seat WHERE id = (item->>'recipientSeatId')::uuid;
    SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = recipient.account_id AND state = 'active';
    PERFORM app.ensure_inventory(owner, (item->>'sourceAssetId')::uuid);
  END LOOP;
  SELECT array_agg(DISTINCT (value->>'sourceAssetId')::uuid) INTO assets FROM jsonb_array_elements(allocation->'allocations');
  PERFORM i.id FROM app.inventory_asset i JOIN app.asset_owner o ON o.id = i.owner_id WHERE o.account_id = ANY(actors) AND i.asset_definition_id = ANY(assets) ORDER BY i.id FOR NO KEY UPDATE OF i;
  UPDATE app.asset_hold h
  SET state = CASE WHEN r.outcome <> 'win' OR s.match_seat_id = ANY(r.winner_seat_ids) THEN 'released' ELSE 'consumed' END
  FROM app.ante_stake s WHERE s.commitment_id = c.id AND h.id = s.hold_id AND h.state = 'held';
  FOR item IN SELECT * FROM jsonb_array_elements(allocation->'allocations') LOOP
    classification := item->>'classification';
    IF classification IN ('return', 'ai_unissued') THEN CONTINUE; END IF;
    asset := (item->>'sourceAssetId')::uuid;
    quantity := (item->>'quantity')::numeric;
    source_ref := 'ante-allocation:' || app.auth_json_hash(item);
    SELECT * INTO STRICT source_stake FROM app.ante_stake WHERE id = (item->>'sourceStakeId')::uuid;
    IF classification IN ('transfer', 'retire') THEN
      SELECT owner_id INTO STRICT source_owner FROM app.asset_hold WHERE id = source_stake.hold_id;
      SELECT id INTO STRICT source_inventory FROM app.inventory_asset WHERE owner_id = source_owner AND asset_definition_id = asset;
      INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (operation, source_inventory, 'debit', quantity, CASE WHEN classification = 'retire' THEN 'ante_retire' ELSE 'ante_transfer' END, source_ref);
    END IF;
    IF classification IN ('transfer', 'ai_issue') THEN
      SELECT * INTO STRICT recipient FROM app.match_seat WHERE id = (item->>'recipientSeatId')::uuid;
      SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = recipient.account_id AND state = 'active';
      target_inventory := app.ensure_inventory(owner, asset);
      INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (operation, target_inventory, 'credit', quantity, CASE WHEN classification = 'ai_issue' THEN 'ai_ante_loss' ELSE 'ante_transfer' END, source_ref);
      IF classification = 'ai_issue' AND recipient.account_id IS NOT NULL AND c.start_day_utc IS NOT NULL THEN
        INSERT INTO app.ai_win_bucket(account_id, utc_day, won_coins, matches_played, revision)
        VALUES (recipient.account_id, c.start_day_utc, 0, 0, 0) ON CONFLICT (account_id, utc_day) DO NOTHING;
        UPDATE app.ai_win_bucket
        SET won_coins = won_coins + quantity, revision = revision + 1
        WHERE account_id = recipient.account_id AND utc_day = c.start_day_utc;
      END IF;
    END IF;
  END LOOP;
  FOR exposure IN SELECT * FROM app.ai_loss_exposure WHERE commitment_id = c.id ORDER BY bucket_id, id FOR NO KEY UPDATE LOOP
    SELECT coalesce(sum(s.estimated_value_coins), 0) INTO loss FROM app.ante_stake s
    WHERE s.ai_exposure_id = exposure.id AND r.outcome = 'win' AND NOT (s.match_seat_id = ANY(r.winner_seat_ids));
    UPDATE app.ai_loss_exposure SET state = CASE WHEN loss > 0 THEN 'settled' ELSE 'released' END, loss_coins = loss WHERE id = exposure.id;
    UPDATE app.ai_loss_bucket SET lost_coins = lost_coins + loss, revision = revision + 1 WHERE id = exposure.bucket_id;
  END LOOP;
  UPDATE app.ante_commitment
  SET state = allocation->>'kind', settlement_result_id = r.id, settlement = allocation,
      allocation_evidence_ref = 'sha256:' || app.auth_json_hash(allocation), settlement_operation_id = operation
  WHERE id = c.id;
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', c.id, 'state', allocation->>'kind', 'operationId', operation, 'allocationRef', 'sha256:' || app.auth_json_hash(allocation)));
END $$;

-- ---------------------------------------------------------------------------
-- 7. Predictions Hardening (maturity gate + 24h pre-observation cutoff)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.prediction_command_terms(p_input jsonb) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  command jsonb;
  request_id uuid;
  printing uuid;
  probe uuid;
  closed timestamptz;
  started timestamptz;
  deadline timestamptz;
  value text;
BEGIN
  IF p_input->>'kind' IS DISTINCT FROM 'publish_market' THEN RETURN app.prediction_order_terms(p_input); END IF;
  IF jsonb_typeof(p_input) IS DISTINCT FROM 'object' OR octet_length(p_input::text) > 4096
  OR (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(p_input) k) IS DISTINCT FROM ARRAY['command', 'kind']::text[]
  OR jsonb_typeof(p_input->'command') IS DISTINCT FROM 'object' THEN RETURN NULL; END IF;
  command := p_input->'command';
  IF (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(command) k) IS DISTINCT FROM
  ARRAY['condition', 'deadline', 'observationStartsAt', 'printingId', 'probeId', 'requestId', 'targetUsd', 'tradingClosesAt']::text[] THEN RETURN NULL; END IF;
  FOREACH value IN ARRAY ARRAY['printingId', 'probeId', 'requestId', 'targetUsd', 'condition', 'tradingClosesAt', 'observationStartsAt', 'deadline'] LOOP
    IF jsonb_typeof(command->value) IS DISTINCT FROM 'string' THEN RETURN NULL; END IF;
  END LOOP;
  IF NOT app.price_decimal_valid(command->>'targetUsd') OR (command->>'targetUsd')::numeric <= 0
  OR command->>'condition' NOT IN ('reached_by', 'at_deadline') THEN RETURN NULL; END IF;
  FOREACH value IN ARRAY ARRAY['tradingClosesAt', 'observationStartsAt', 'deadline'] LOOP
    IF command->>value !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]{1,6})?(Z|[+-][0-9]{2}:[0-9]{2})$' THEN RETURN NULL; END IF;
  END LOOP;
  request_id := (command->>'requestId')::uuid;
  printing := (command->>'printingId')::uuid;
  probe := (command->>'probeId')::uuid;
  IF '00000000-0000-0000-0000-000000000000'::uuid IN (request_id, printing, probe) THEN RETURN NULL; END IF;
  closed := (command->>'tradingClosesAt')::timestamptz;
  started := (command->>'observationStartsAt')::timestamptz;
  deadline := (command->>'deadline')::timestamptz;
  IF closed > started - interval '24 hours' OR started > deadline OR deadline > started + interval '366 days' THEN RETURN NULL; END IF;
  RETURN jsonb_build_object(
    'requestId', request_id,
    'scope', 'prediction_publish',
    'targetId', printing,
    'terms', jsonb_build_object(
      'target', command->>'targetUsd',
      'condition', command->>'condition',
      'tradingClosesAt', closed,
      'observationStartsAt', started,
      'deadline', deadline,
      'probeId', probe
    )
  );
EXCEPTION WHEN invalid_text_representation OR invalid_parameter_value OR numeric_value_out_of_range OR datetime_field_overflow OR invalid_datetime_format THEN RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION app.publish_prediction(
  p_actor uuid, p_printing uuid, p_target text, p_condition text,
  p_close timestamptz, p_start timestamptz, p_deadline timestamptz, p_probe uuid, p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  receipt app.command_receipt;
  evidence jsonb;
  market app.prediction_market;
  slots integer;
  terminal date;
  result uuid := gen_random_uuid();
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'prediction_publish', p_printing::text, jsonb_build_object(
    'target', p_target, 'condition', p_condition, 'tradingClosesAt', p_close, 'observationStartsAt', p_start, 'deadline', p_deadline, 'probeId', p_probe
  ));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor FOR NO KEY UPDATE;
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_actor AND state = 'active') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'predictions unlock at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  IF NOT app.price_decimal_valid(p_target) OR p_target::numeric <= 0 OR p_condition IS NULL OR p_condition NOT IN ('reached_by', 'at_deadline')
  OR p_close IS NULL OR p_start IS NULL OR p_deadline IS NULL OR NOT isfinite(p_close) OR NOT isfinite(p_start) OR NOT isfinite(p_deadline)
  OR p_close <= clock_timestamp() OR p_close > p_start - interval '24 hours' OR p_start > p_deadline OR p_deadline > p_start + interval '366 days' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('terms', 'invalid future sampled-price terms; trading must close at least 24 hours before observation starts'));
  END IF;
  evidence := app.prediction_publication_price(p_printing, p_probe);
  IF evidence->>'status' <> 'success' THEN RETURN app.finish_account_command(receipt.id, false, evidence->'data'); END IF;
  market.observation_starts_at := p_start;
  market.deadline := p_deadline;
  SELECT count(*), max(s.slot) INTO slots, terminal FROM app.prediction_slots(market) s;
  IF slots = 0 OR slots > 366 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('terms', 'at least one complete daily acceptance window required'));
  END IF;
  INSERT INTO app.prediction_market(
    id, creator_id, printing_id, price_metric_ref, target_usd_decimal, condition, deadline, trading_closes_at,
    observation_starts_at, sampling_policy_ref, terminal_slot_ref, rules_revision, payout_coins, next_order_sequence, state, publication_probe_id
  ) VALUES (
    result, p_actor, p_printing, evidence->'data'->>'priceMetric', p_target, p_condition, p_deadline, p_close, p_start,
    'scryfall-daily-12-13-utc-v1', terminal::text, 'scryfall-sampled-gte-v1', 100, 1, 'open', p_probe
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', result));
END $$;

CREATE OR REPLACE FUNCTION app.place_prediction_order(p_actor uuid, p_market uuid, p_side text, p_limit text, p_quantity text, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  market app.prediction_market;
  owner uuid;
  coin uuid;
  inventory uuid;
  available numeric;
  limit_cost numeric;
  quantity numeric;
  reserve numeric;
  operation uuid;
  hold uuid;
  created uuid := gen_random_uuid();
  candidate app.prediction_order;
  needed numeric;
  take numeric;
  pair uuid;
  match_operation uuid;
  yes_cost numeric;
  no_cost numeric;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'prediction_order', p_market::text, jsonb_build_object('side', p_side, 'limit', p_limit, 'quantity', p_quantity));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF p_side IS NULL OR p_side NOT IN ('yes', 'no') OR p_limit IS NULL OR p_limit !~ '^[1-9][0-9]?$'
  OR p_quantity IS NULL OR p_quantity !~ '^[1-9][0-9]{0,77}$' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('order', 'invalid whole-contract bid'));
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.prediction_market WHERE id = p_market) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('market', 'prediction market unavailable'));
  END IF;
  market := app.lock_prediction_market(p_market, p_actor);
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_actor AND state = 'active') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'predictions unlock at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  IF market.state <> 'open' OR clock_timestamp() >= market.trading_closes_at THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('market', 'prediction trading is closed'));
  END IF;
  IF (SELECT count(*) FROM app.prediction_order WHERE market_id = p_market) >= market.order_capacity THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('market', 'prediction order capacity reached'));
  END IF;
  limit_cost := p_limit::numeric;
  quantity := p_quantity::numeric;
  reserve := limit_cost * quantity;
  IF reserve >= power(10::numeric, 78) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('quantity', 'reservation exceeds supported precision'));
  END IF;
  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  inventory := app.ensure_inventory(owner, coin);
  PERFORM id FROM app.inventory_asset WHERE id = inventory FOR NO KEY UPDATE;
  SELECT a.available INTO available FROM app.asset_availability a WHERE a.id = inventory;
  IF available < reserve THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins')); END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('prediction_order', created::text, 'prediction_order', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
  INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
  VALUES (owner, 'prediction', created::text, 'held', operation) RETURNING id INTO hold;
  INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, inventory, reserve);
  INSERT INTO app.prediction_order(id, market_id, account_id, hold_id, side, limit_cost_coins, quantity, filled_quantity, accepted_sequence, state, accepted_at)
  VALUES (created, p_market, p_actor, hold, p_side, limit_cost, quantity, 0, market.next_order_sequence, 'open', clock_timestamp());
  UPDATE app.prediction_market SET next_order_sequence = next_order_sequence + 1, orders_revision = orders_revision + 1 WHERE id = p_market;

  needed := quantity;
  FOR candidate IN
    SELECT * FROM app.prediction_order
    WHERE market_id = p_market AND side <> p_side AND state = 'open'
      AND limit_cost_coins + limit_cost >= 100 AND account_id <> p_actor
    ORDER BY limit_cost_coins DESC, accepted_sequence FOR NO KEY UPDATE
  LOOP
    EXIT WHEN needed = 0;
    IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = candidate.account_id AND state = 'active') THEN
      PERFORM app.cancel_prediction_unfilled(candidate.id, 'closed'); CONTINUE;
    END IF;
    take := least(needed, candidate.quantity - candidate.filled_quantity);
    IF p_side = 'yes' THEN no_cost := take * candidate.limit_cost_coins; yes_cost := take * 100 - no_cost;
    ELSE yes_cost := take * candidate.limit_cost_coins; no_cost := take * 100 - yes_cost; END IF;
    pair := gen_random_uuid();
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('prediction_match', pair::text, 'prediction_match', p_actor, clock_timestamp(), 'pending') RETURNING id INTO match_operation;
    INSERT INTO app.prediction_pair(id, market_id, yes_order_id, no_order_id, quantity, fixed_payout_coins, yes_actual_cost_coins, no_actual_cost_coins, match_operation_id, matched_at)
    VALUES (pair, p_market, CASE WHEN p_side = 'yes' THEN created ELSE candidate.id END, CASE WHEN p_side = 'no' THEN created ELSE candidate.id END, take, 100, yes_cost, no_cost, match_operation, clock_timestamp());
    UPDATE app.prediction_order SET filled_quantity = filled_quantity + take, state = CASE WHEN filled_quantity + take = app.prediction_order.quantity THEN 'filled' ELSE 'open' END WHERE id = candidate.id;
    UPDATE app.prediction_order SET filled_quantity = filled_quantity + take WHERE id = created;
    PERFORM app.refresh_prediction_hold(candidate.id);
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = match_operation;
    needed := needed - take;
  END LOOP;
  IF needed = 0 THEN UPDATE app.prediction_order SET state = 'filled' WHERE id = created; END IF;
  PERFORM app.refresh_prediction_hold(created);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', created));
END $$;

-- ---------------------------------------------------------------------------
-- 8. Hybrid Ranked Ladder, Watermarked Peak Payouts, Daily Win +1/+2,
--    Foundations Welcome Half-Deck Claims, and Card Salvage Forge
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.validate_rank_policy(p_policy jsonb) RETURNS boolean
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  item jsonb;
  last_min numeric := -1;
  index_value integer := 0;
  names text[] := ARRAY['bronze', 'silver', 'gold', 'platinum', 'diamond', 'mythic'];
BEGIN
  IF jsonb_typeof(p_policy) IS DISTINCT FROM 'object'
  OR p_policy->>'version' NOT IN ('elo-v1', 'hybrid-ladder-v1')
  OR EXISTS (SELECT 1 FROM jsonb_object_keys(p_policy) k WHERE k NOT IN ('version', 'initial', 'k', 'divisor', 'resetNumerator', 'resetDenominator', 'tiers'))
  OR EXISTS (SELECT 1 FROM unnest(ARRAY['initial', 'k', 'divisor', 'resetNumerator', 'resetDenominator']) k WHERE jsonb_typeof(p_policy->k) IS DISTINCT FROM 'string' OR p_policy->>k !~ '^(0|[1-9][0-9]{0,8})$')
  OR jsonb_typeof(p_policy->'tiers') IS DISTINCT FROM 'array' THEN
    RETURN false;
  END IF;
  IF (p_policy->>'divisor')::numeric = 0 OR (p_policy->>'resetDenominator')::numeric = 0 OR (p_policy->>'k')::numeric = 0 OR jsonb_array_length(p_policy->'tiers') <> 6 THEN
    RETURN false;
  END IF;
  FOR item IN SELECT * FROM jsonb_array_elements(p_policy->'tiers') LOOP
    index_value := index_value + 1;
    IF jsonb_typeof(item) IS DISTINCT FROM 'object' OR item->>'tier' IS DISTINCT FROM names[index_value]
    OR EXISTS (SELECT 1 FROM jsonb_object_keys(item) k WHERE k NOT IN ('tier', 'minimum', 'reward'))
    OR EXISTS (SELECT 1 FROM unnest(ARRAY['minimum', 'reward']) k WHERE jsonb_typeof(item->k) IS DISTINCT FROM 'string' OR item->>k !~ '^(0|[1-9][0-9]{0,8})$') THEN
      RETURN false;
    END IF;
    IF (item->>'minimum')::numeric <= last_min OR (index_value = 1 AND (item->>'minimum')::numeric <> 0) THEN
      RETURN false;
    END IF;
    last_min := (item->>'minimum')::numeric;
  END LOOP;
  RETURN true;
END $$;

-- Account-wide seasonal peak payout watermark (single highest tier across all ranked formats, 40/60 split)
CREATE TABLE app.account_season_peak_payout (
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  season_id uuid NOT NULL REFERENCES app.season(id) ON DELETE RESTRICT,
  peak_tier text NOT NULL CHECK (peak_tier IN ('bronze', 'silver', 'gold', 'platinum', 'diamond', 'mythic')),
  immediate_paid_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (immediate_paid_coins >= 0 AND scale(immediate_paid_coins) = 0),
  season_end_paid_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (season_end_paid_coins >= 0 AND scale(season_end_paid_coins) = 0),
  qualifying_games_in_season integer NOT NULL DEFAULT 0 CHECK (qualifying_games_in_season >= 0),
  revision numeric(78,0) NOT NULL DEFAULT 0 CHECK (revision >= 0 AND scale(revision) = 0),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (account_id, season_id)
);

ALTER TABLE app.account_season_peak_payout ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_season_peak_payout FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_season_peak_payout FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.account_season_peak_payout TO service_role, authenticated;
CREATE POLICY own_season_peak_payout_read ON app.account_season_peak_payout
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

-- Allow +1 (BO1/BO3 game win) or +2 (matchmade 4P Commander winner) atomic increments on daily_win_bucket
CREATE OR REPLACE FUNCTION app.guard_daily_win_history() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.wins <> 0 OR NEW.issued_coins <> 0 OR NEW.revision <> 0 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'daily win history requires its original empty bucket';
    END IF;
    RETURN NEW;
  END IF;
  IF TG_OP = 'DELETE' OR (NEW.id, NEW.account_id, NEW.utc_day) IS DISTINCT FROM (OLD.id, OLD.account_id, OLD.utc_day)
  OR (NEW IS DISTINCT FROM OLD AND ((NEW.wins - OLD.wins) NOT IN (1, 2) OR NEW.revision <> OLD.revision + 1)) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'daily win history cannot be erased or rewritten';
  END IF;
  RETURN NEW;
END $$;

-- Pick-2-of-5 Foundations Welcome Half-Deck claim ledger (immutable once claimed)
CREATE TABLE app.starter_welcome_claim (
  account_id uuid PRIMARY KEY REFERENCES app.account(id) ON DELETE RESTRICT,
  deck_codes text[] NOT NULL CHECK (
    cardinality(deck_codes) = 2
    AND deck_codes[1] <> deck_codes[2]
    AND deck_codes <@ ARRAY['fdn_welcome_white', 'fdn_welcome_blue', 'fdn_welcome_black', 'fdn_welcome_red', 'fdn_welcome_green']::text[]
  ),
  origin text NOT NULL DEFAULT 'starter_welcome' CHECK (origin = 'starter_welcome'),
  grant_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  claimed_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.starter_welcome_claim ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.starter_welcome_claim FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.starter_welcome_claim FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.starter_welcome_claim TO service_role, authenticated;
CREATE POLICY own_starter_welcome_claim_read ON app.starter_welcome_claim
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

CREATE TRIGGER starter_welcome_claim_immutable
  BEFORE UPDATE OR DELETE ON app.starter_welcome_claim
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- Zero-Coin Card Salvage Forge burn ledger (pure card-to-card sink, excludes starter_welcome)
CREATE TABLE app.salvage_forge_burn (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  source_rarity text NOT NULL CHECK (source_rarity IN ('common', 'uncommon', 'rare', 'mythic')),
  target_rarity text NOT NULL CHECK (target_rarity IN ('uncommon', 'rare', 'mythic')),
  cards_burned integer NOT NULL CHECK (cards_burned IN (4, 8)),
  crafted_printing_id uuid NOT NULL REFERENCES app.printing(id) ON DELETE RESTRICT,
  operation_id uuid NOT NULL UNIQUE REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  burned_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (
    (source_rarity = 'common' AND target_rarity = 'uncommon' AND cards_burned = 8)
    OR (source_rarity = 'uncommon' AND target_rarity = 'rare' AND cards_burned = 8)
    OR (source_rarity = 'rare' AND target_rarity = 'mythic' AND cards_burned = 8)
    OR (source_rarity = 'mythic' AND target_rarity = 'mythic' AND cards_burned = 4)
  )
);

CREATE INDEX salvage_forge_burn_account_idx ON app.salvage_forge_burn (account_id, burned_at DESC);

ALTER TABLE app.salvage_forge_burn ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.salvage_forge_burn FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.salvage_forge_burn FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.salvage_forge_burn TO service_role, authenticated;
CREATE POLICY own_salvage_forge_burn_read ON app.salvage_forge_burn
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

CREATE TRIGGER salvage_forge_burn_immutable
  BEFORE UPDATE OR DELETE ON app.salvage_forge_burn
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

COMMIT;
