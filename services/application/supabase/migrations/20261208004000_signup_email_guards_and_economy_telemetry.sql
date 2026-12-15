-- Signup Email Guards (Disposable Domain Blocklist + Normalized Email Hash Dedup)
-- & Privacy-Preserving Server-Side Economy Anomaly Telemetry
--
-- Privacy invariant:
--   - Zero client tracking, zero device fingerprinting, zero extra PII.
--   - `app.account.normalized_email_hash` stores only a one-way SHA-256 hash of
--     the canonicalized email address (never raw email text).
--   - Economy telemetry functions query only existing gameplay ledger tables and
--     are restricted strictly to `service_role`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Disposable email domain blocklist & canonical email normalization
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS app.disposable_email_domain (
  domain text PRIMARY KEY CHECK (domain = lower(btrim(domain)) AND domain ~ '^[a-z0-9.-]+\.[a-z]{2,}$'),
  added_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.disposable_email_domain ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.disposable_email_domain FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.disposable_email_domain FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.disposable_email_domain TO service_role;

INSERT INTO app.disposable_email_domain (domain) VALUES
  ('10minutemail.com'),
  ('10minutemail.net'),
  ('10minutemail.org'),
  ('20minutemail.com'),
  ('33mail.com'),
  ('burnermail.io'),
  ('crazymailing.com'),
  ('deadaddress.com'),
  ('discard.email'),
  ('discardmail.com'),
  ('discardmail.de'),
  ('disposableemailaddresses.com'),
  ('dispostable.com'),
  ('dropmail.me'),
  ('emailondeck.com'),
  ('emailtemporaneo.it'),
  ('fakeinbox.com'),
  ('fakemail.net'),
  ('fakemailgenerator.com'),
  ('getairmail.com'),
  ('getnada.com'),
  ('grr.la'),
  ('guerrillamail.biz'),
  ('guerrillamail.com'),
  ('guerrillamail.de'),
  ('guerrillamail.info'),
  ('guerrillamail.net'),
  ('guerrillamail.org'),
  ('guerrillamailblock.com'),
  ('harakirimail.com'),
  ('inboxbear.com'),
  ('inboxkitten.com'),
  ('jetable.org'),
  ('mailcatch.com'),
  ('maildrop.cc'),
  ('maildu.de'),
  ('mailinator.com'),
  ('mailinator.net'),
  ('mailinator.org'),
  ('mailinator2.com'),
  ('mailnesia.com'),
  ('mailnull.com'),
  ('mailsac.com'),
  ('mailtemp.info'),
  ('mintemail.com'),
  ('moakt.com'),
  ('moakt.ws'),
  ('mohmal.com'),
  ('mytemp.email'),
  ('nada.email'),
  ('nada.ltd'),
  ('pokemail.net'),
  ('sharklasers.com'),
  ('spam4.me'),
  ('spambox.us'),
  ('spamfree24.org'),
  ('spamgourmet.com'),
  ('spamherelots.com'),
  ('spamhole.com'),
  ('spamspot.com'),
  ('temp-mail.io'),
  ('temp-mail.org'),
  ('temp-mail.ru'),
  ('tempail.com'),
  ('tempemail.net'),
  ('tempinbox.com'),
  ('tempmail.com'),
  ('tempmail.de'),
  ('tempmail.net'),
  ('tempmail.plus'),
  ('tempmailo.com'),
  ('tempr.email'),
  ('throwawaymail.com'),
  ('tmpmail.net'),
  ('tmpmail.org'),
  ('trash-mail.com'),
  ('trashmail.at'),
  ('trashmail.com'),
  ('trashmail.de'),
  ('trashmail.me'),
  ('trashmail.net'),
  ('trashmail.org'),
  ('wegwerfmail.de'),
  ('wegwerfmail.net'),
  ('wegwerfmail.org'),
  ('yopmail.com'),
  ('yopmail.fr'),
  ('yopmail.net')
ON CONFLICT (domain) DO NOTHING;

-- Canonicalize an email address for alias deduplication:
--   - lowercase + trim
--   - googlemail.com -> gmail.com
--   - strip `+tag` subaddressing from local part
--   - strip dots `.` from Gmail local part
CREATE OR REPLACE FUNCTION app.normalize_email(p_email text) RETURNS text
LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = '' AS $$
DECLARE
  cleaned text := lower(btrim(p_email));
  at_pos integer := position('@' IN cleaned);
  local_part text;
  domain_part text;
BEGIN
  IF at_pos <= 1 OR at_pos >= length(cleaned) THEN
    RETURN cleaned;
  END IF;

  local_part := substr(cleaned, 1, at_pos - 1);
  domain_part := substr(cleaned, at_pos + 1);

  IF domain_part = 'googlemail.com' THEN
    domain_part := 'gmail.com';
  END IF;

  IF position('+' IN local_part) > 0 THEN
    local_part := split_part(local_part, '+', 1);
  END IF;

  IF domain_part = 'gmail.com' THEN
    local_part := replace(local_part, '.', '');
  END IF;

  RETURN local_part || '@' || domain_part;
END $$;

CREATE OR REPLACE FUNCTION app.email_domain_is_disposable(p_email text) RETURNS boolean
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  cleaned text := lower(btrim(coalesce(p_email, '')));
  at_pos integer := position('@' IN cleaned);
  domain_part text;
BEGIN
  IF at_pos <= 1 OR at_pos >= length(cleaned) THEN
    RETURN false;
  END IF;
  domain_part := substr(cleaned, at_pos + 1);
  RETURN EXISTS (
    SELECT 1
    FROM app.disposable_email_domain d
    WHERE d.domain = domain_part
       OR domain_part LIKE '%.' || d.domain
  );
END $$;

-- ---------------------------------------------------------------------------
-- 2. Privacy-preserving normalized_email_hash on app.account + unique index
-- ---------------------------------------------------------------------------
ALTER TABLE app.account
  ADD COLUMN IF NOT EXISTS normalized_email_hash text;

CREATE UNIQUE INDEX IF NOT EXISTS account_normalized_email_hash_active_uidx
  ON app.account (normalized_email_hash)
  WHERE normalized_email_hash IS NOT NULL
    AND state IN ('active', 'deletion_pending');

-- Backfill existing active/deletion_pending accounts from auth.users.email.
UPDATE app.account a
SET normalized_email_hash = encode(
  sha256(convert_to(app.normalize_email(u.email), 'UTF8')),
  'hex'
)
FROM auth.users u
WHERE u.id = a.auth_subject
  AND u.email IS NOT NULL
  AND btrim(u.email) <> ''
  AND a.normalized_email_hash IS NULL;

-- Harden `app.register_account` to enforce disposable-domain blocking,
-- normalized-email deduplication, and automatic `welcome-v2` assignment.
CREATE OR REPLACE FUNCTION app.register_account(
  p_subject uuid,
  p_session uuid,
  p_username text,
  p_back uuid,
  p_sleeve uuid,
  p_dice uuid
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  result uuid;
  existing_method text;
  existing_state text;
  authority jsonb;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
  user_email text;
  email_hash text := NULL;
BEGIN
  SELECT u.email INTO user_email
  FROM auth.users u
  WHERE u.id = p_subject
  FOR KEY SHARE;
  IF NOT FOUND THEN
    RAISE EXCEPTION USING ERRCODE = '28000', MESSAGE = 'Auth subject unavailable';
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('signup:' || p_subject::text, 0));

  SELECT id, sign_in_method, state INTO result, existing_method, existing_state
  FROM app.account
  WHERE auth_subject = p_subject
  FOR UPDATE;

  authority := app.read_auth_session_authority(p_subject, p_session);
  IF authority IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '28000', MESSAGE = 'verified live Auth authority required';
  END IF;

  IF result IS NOT NULL THEN
    IF existing_method IS DISTINCT FROM authority->>'method' OR existing_state <> 'active' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'account method or lifecycle does not permit registration';
    END IF;
    RETURN result;
  END IF;

  IF user_email IS NOT NULL AND btrim(user_email) <> '' THEN
    IF app.email_domain_is_disposable(user_email) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'disposable email domains are not permitted';
    END IF;
    email_hash := encode(sha256(convert_to(app.normalize_email(user_email), 'UTF8')), 'hex');
    IF EXISTS (
      SELECT 1 FROM app.account a
      WHERE a.normalized_email_hash = email_hash
        AND a.state IN ('active', 'deletion_pending')
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23505', MESSAGE = 'an account already exists for this email address';
    END IF;
  END IF;

  IF NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_back AND kind = 'back' AND state = 'active' AND is_free)
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_sleeve AND kind = 'sleeve' AND state = 'active' AND is_free)
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_dice AND kind = 'dice' AND state = 'active' AND is_free) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified free cosmetics are not configured';
  END IF;

  INSERT INTO app.account(auth_subject, username, sign_in_method, normalized_email_hash, created_at, state)
  VALUES (p_subject, p_username, authority->>'method', email_hash, clock_timestamp(), 'active')
  RETURNING id INTO result;

  INSERT INTO app.profile(account_id, default_back_id, default_sleeve_id, default_dice_id)
  VALUES (result, p_back, p_sleeve, p_dice);

  INSERT INTO app.asset_owner(account_id, state)
  VALUES (result, 'active')
  RETURNING id INTO owner;

  INSERT INTO app.asset_definition(kind, currency_key)
  VALUES ('coin', 'coin')
  ON CONFLICT (currency_key) DO NOTHING;

  SELECT id INTO STRICT coin
  FROM app.asset_definition
  WHERE kind = 'coin' AND currency_key = 'coin';

  inventory := app.ensure_inventory(owner, coin);

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('signup', result::text, 'signup', result, clock_timestamp(), 'pending')
  RETURNING id INTO operation;

  -- Staged signup coins: 4,500 on Day 0 + 10,000 across the unified welcome-v2 Milestone.
  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (operation, inventory, 'credit', 4500, 'signup', result::text);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

  INSERT INTO app.cosmetic_grant(account_id, cosmetic_id, source_kind, state)
  SELECT result, id, 'free', 'active'
  FROM app.cosmetic
  WHERE is_free AND state = 'active';

  PERFORM app.ensure_account_quests(result);
  PERFORM app.ensure_account_milestones(result);

  RETURN result;
END $$;

-- ---------------------------------------------------------------------------
-- 3. Privacy-Preserving Server-Side Economy Anomaly Telemetry (service_role)
-- ---------------------------------------------------------------------------

-- 3a. Hub-and-spoke Direct Trade funnels: recipients receiving net coin inflows
--     from >= 3 distinct counterparties over the lookback window.
CREATE OR REPLACE FUNCTION app.economy_anomaly_trade_funnels(
  p_days integer DEFAULT 30
) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH cutoff AS (
    SELECT clock_timestamp() - make_interval(days => greatest(1, least(coalesce(p_days, 30), 365))) AS since_ts
  ),
  coin_def AS (
    SELECT id FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin' LIMIT 1
  ),
  trade_ops AS (
    SELECT
      op.id AS op_id,
      ao.account_id,
      sum(CASE WHEN lp.direction = 'credit' THEN lp.quantity ELSE -lp.quantity END) AS net_coins
    FROM app.ledger_operation op
    JOIN app.ledger_posting lp ON lp.operation_id = op.id
    JOIN app.inventory_asset ia ON ia.id = lp.inventory_asset_id
    JOIN app.asset_owner ao ON ao.id = ia.owner_id
    JOIN coin_def cd ON cd.id = ia.asset_definition_id
    CROSS JOIN cutoff c
    WHERE op.state = 'committed'
      AND op.kind IN ('trade_settlement', 'trade_session_settlement')
      AND op.created_at >= c.since_ts
      AND ao.account_id IS NOT NULL
    GROUP BY op.id, ao.account_id
  ),
  pairs AS (
    SELECT
      r.account_id AS recipient_id,
      s.account_id AS sender_id,
      sum(r.net_coins) AS net_inflow_coins,
      count(*) AS trade_count
    FROM trade_ops r
    JOIN trade_ops s ON s.op_id = r.op_id AND s.account_id <> r.account_id
    WHERE r.net_coins > 0 AND s.net_coins < 0
    GROUP BY r.account_id, s.account_id
  ),
  hubs AS (
    SELECT
      p.recipient_id,
      count(DISTINCT p.sender_id)::integer AS distinct_senders,
      sum(p.trade_count)::integer AS total_trades,
      sum(p.net_inflow_coins)::bigint AS total_inflow_coins
    FROM pairs p
    GROUP BY p.recipient_id
    HAVING count(DISTINCT p.sender_id) >= 3
       AND sum(p.net_inflow_coins) >= 5000
    ORDER BY sum(p.net_inflow_coins) DESC
    LIMIT 25
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'recipientAccountId', h.recipient_id,
    'distinctSenders', h.distinct_senders,
    'totalTrades', h.total_trades,
    'totalInflowCoins', h.total_inflow_coins
  )), '[]'::jsonb)
  FROM hubs h;
$$;

-- 3b. Thin-market alt drains: mature sellers receiving >= 2 fills from restricted
--     buyers on low-volume assets near thin-market ceilings.
CREATE OR REPLACE FUNCTION app.economy_anomaly_thin_market_drains(
  p_days integer DEFAULT 7
) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH cutoff AS (
    SELECT clock_timestamp() - make_interval(days => greatest(1, least(coalesce(p_days, 7), 90))) AS since_ts
  ),
  asset_depth AS (
    SELECT
      f.asset_definition_id,
      count(*) AS mature_sales_30d
    FROM app.market_fill f
    WHERE f.filled_at >= clock_timestamp() - interval '30 days'
      AND NOT f.buyer_restricted
      AND NOT f.seller_restricted
    GROUP BY f.asset_definition_id
  ),
  suspect_fills AS (
    SELECT
      f.seller_id,
      f.buyer_id,
      f.order_total_coins
    FROM app.market_fill f
    LEFT JOIN asset_depth d ON d.asset_definition_id = f.asset_definition_id
    CROSS JOIN cutoff c
    WHERE f.filled_at >= c.since_ts
      AND f.buyer_restricted
      AND NOT f.seller_restricted
      AND coalesce(d.mature_sales_30d, 0) < 10
      AND f.unit_price_coins >= 120
  ),
  agg AS (
    SELECT
      seller_id,
      count(DISTINCT buyer_id)::integer AS restricted_buyers,
      count(*)::integer AS fill_count,
      sum(order_total_coins)::bigint AS total_coins
    FROM suspect_fills
    GROUP BY seller_id
    HAVING count(DISTINCT buyer_id) >= 2
       AND sum(order_total_coins) >= 1500
    ORDER BY sum(order_total_coins) DESC
    LIMIT 25
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'sellerAccountId', a.seller_id,
    'restrictedBuyers', a.restricted_buyers,
    'fillCount', a.fill_count,
    'totalCoins', a.total_coins
  )), '[]'::jsonb)
  FROM agg a;
$$;

-- 3c. Lopsided prediction funnels: mature accounts repeatedly matched on the
--     low-cost side (<= 10 coins/contract) against restricted accounts.
CREATE OR REPLACE FUNCTION app.economy_anomaly_prediction_funnels(
  p_days integer DEFAULT 14
) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH cutoff AS (
    SELECT clock_timestamp() - make_interval(days => greatest(1, least(coalesce(p_days, 14), 90))) AS since_ts
  ),
  lopsided AS (
    SELECT
      CASE
        WHEN pp.yes_actual_cost_coins / greatest(1, pp.quantity) <= 10 THEN yo.account_id
        ELSE noo.account_id
      END AS beneficiary_id,
      CASE
        WHEN pp.yes_actual_cost_coins / greatest(1, pp.quantity) <= 10 THEN noo.account_id
        ELSE yo.account_id
      END AS counterparty_id,
      CASE
        WHEN pp.yes_actual_cost_coins / greatest(1, pp.quantity) <= 10 THEN pp.no_actual_cost_coins
        ELSE pp.yes_actual_cost_coins
      END AS transferred_stake
    FROM app.prediction_pair pp
    JOIN app.prediction_order yo ON yo.id = pp.yes_order_id
    JOIN app.prediction_order noo ON noo.id = pp.no_order_id
    CROSS JOIN cutoff c
    WHERE pp.matched_at >= c.since_ts
      AND (
        pp.yes_actual_cost_coins / greatest(1, pp.quantity) <= 10
        OR pp.no_actual_cost_coins / greatest(1, pp.quantity) <= 10
      )
  ),
  agg AS (
    SELECT
      beneficiary_id,
      count(DISTINCT counterparty_id)::integer AS distinct_counterparties,
      count(*)::integer AS pair_count,
      sum(transferred_stake)::bigint AS total_counterparty_stake
    FROM lopsided
    WHERE app.account_trade_restricted(counterparty_id)
      AND NOT app.account_trade_restricted(beneficiary_id)
    GROUP BY beneficiary_id
    HAVING count(*) >= 2
       AND sum(transferred_stake) >= 800
    ORDER BY sum(transferred_stake) DESC
    LIMIT 25
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'beneficiaryAccountId', a.beneficiary_id,
    'distinctCounterparties', a.distinct_counterparties,
    'pairCount', a.pair_count,
    'totalCounterpartyStake', a.total_counterparty_stake
  )), '[]'::jsonb)
  FROM agg a;
$$;

-- 3d. Weekly coin issuance velocity rollup (top 25 earners by faucet source).
CREATE OR REPLACE FUNCTION app.economy_anomaly_coin_velocity(
  p_days integer DEFAULT 7
) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH cutoff AS (
    SELECT clock_timestamp() - make_interval(days => greatest(1, least(coalesce(p_days, 7), 90))) AS since_ts
  ),
  coin_def AS (
    SELECT id FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin' LIMIT 1
  ),
  faucet_credits AS (
    SELECT
      ao.account_id,
      lp.source_kind,
      sum(lp.quantity)::bigint AS coins
    FROM app.ledger_operation op
    JOIN app.ledger_posting lp ON lp.operation_id = op.id
    JOIN app.inventory_asset ia ON ia.id = lp.inventory_asset_id
    JOIN app.asset_owner ao ON ao.id = ia.owner_id
    JOIN coin_def cd ON cd.id = ia.asset_definition_id
    CROSS JOIN cutoff c
    WHERE op.state = 'committed'
      AND op.created_at >= c.since_ts
      AND lp.direction = 'credit'
      AND ao.account_id IS NOT NULL
      AND lp.source_kind IN (
        'signup',
        'quest_reward_v1',
        'milestone_reward_v1',
        'competitive_win_v1',
        'rank_season_v1',
        'ai_ante_loss',
        'event_house_bonus_payout'
      )
    GROUP BY ao.account_id, lp.source_kind
  ),
  totals AS (
    SELECT
      account_id,
      sum(coins)::bigint AS total_minted_coins,
      jsonb_object_agg(source_kind, coins) AS by_source
    FROM faucet_credits
    GROUP BY account_id
    ORDER BY sum(coins) DESC
    LIMIT 25
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'accountId', t.account_id,
    'totalMintedCoins', t.total_minted_coins,
    'bySource', t.by_source
  )), '[]'::jsonb)
  FROM totals t;
$$;

-- Unified server-side telemetry report (service_role only).
CREATE OR REPLACE FUNCTION app.read_economy_telemetry_report(
  p_days integer DEFAULT 7
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  trade_funnels jsonb := app.economy_anomaly_trade_funnels(greatest(p_days, 30));
  thin_drains jsonb := app.economy_anomaly_thin_market_drains(p_days);
  pred_funnels jsonb := app.economy_anomaly_prediction_funnels(greatest(p_days, 14));
  velocity jsonb := app.economy_anomaly_coin_velocity(p_days);
BEGIN
  RETURN jsonb_build_object(
    'generatedAt', clock_timestamp(),
    'windowDays', p_days,
    'counts', jsonb_build_object(
      'tradeFunnels', jsonb_array_length(trade_funnels),
      'thinMarketDrains', jsonb_array_length(thin_drains),
      'predictionFunnels', jsonb_array_length(pred_funnels)
    ),
    'tradeFunnels', trade_funnels,
    'thinMarketDrains', thin_drains,
    'predictionFunnels', pred_funnels,
    'topCoinVelocity', velocity
  );
END $$;

REVOKE ALL ON FUNCTION
  app.normalize_email(text),
  app.email_domain_is_disposable(text),
  app.economy_anomaly_trade_funnels(integer),
  app.economy_anomaly_thin_market_drains(integer),
  app.economy_anomaly_prediction_funnels(integer),
  app.economy_anomaly_coin_velocity(integer),
  app.read_economy_telemetry_report(integer)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.normalize_email(text),
  app.email_domain_is_disposable(text),
  app.economy_anomaly_trade_funnels(integer),
  app.economy_anomaly_thin_market_drains(integer),
  app.economy_anomaly_prediction_funnels(integer),
  app.economy_anomaly_coin_velocity(integer),
  app.read_economy_telemetry_report(integer)
TO service_role;

COMMIT;
