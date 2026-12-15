-- Batch 2 infrastructure hardening:
-- 1. Atomic Supply Shop Wave 2 & Wave 3 unlock progression (`app.sweep_supply_pool_wave_unlocks`).
-- 2. Automatic quarterly Supply Ballot opening for upcoming seasons in `app.sweep_quarterly_seasons_and_supply`
--    (using canonical `app.booster_product` + `app.booster_recipe`, previous-drop cooldown exclusion,
--    exact 3-month / 168h opening window, and finalizing prior quarters before opening new ballots).
-- 3. Periodic Patreon refresh wake (`spellwake-patreon-refresh-6h`), 4x retry schedule inside
--    12:00-13:00 UTC for `spellwake-prices-daily`, and Vault-configurable API base URL across all wakes.
BEGIN;

CREATE OR REPLACE FUNCTION app.sweep_supply_pool_wave_unlocks() RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  updated_count integer := 0;
BEGIN
  -- Single atomic UPDATE evaluates against each row's latest committed values
  -- under its row lock, preventing lost updates with concurrent `buy_sealed_product`.
  UPDATE app.set_supply_pool p
  SET unlocked_pack_units = least(
        p.remaining_pack_units,
        greatest(
          0,
          (
            CASE
              WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 60.0
                THEN p.starting_pack_units
              WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 30.0
                THEN ceil((p.starting_pack_units::numeric * 2) / 3.0)::bigint
              ELSE ceil(p.starting_pack_units::numeric / 3.0)::bigint
            END
          ) - greatest(0, p.starting_pack_units - p.remaining_pack_units)
        )
      ),
      updated_at = now_ts
  WHERE p.state = 'active'
    AND p.origin IN ('quarterly', 'baseline', 'introduction')
    AND p.unlocked_pack_units < p.remaining_pack_units
    AND least(
          p.remaining_pack_units,
          greatest(
            0,
            (
              CASE
                WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 60.0
                  THEN p.starting_pack_units
                WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 30.0
                  THEN ceil((p.starting_pack_units::numeric * 2) / 3.0)::bigint
                ELSE ceil(p.starting_pack_units::numeric / 3.0)::bigint
              END
            ) - greatest(0, p.starting_pack_units - p.remaining_pack_units)
          )
        ) > p.unlocked_pack_units;

  GET DIAGNOSTICS updated_count = ROW_COUNT;
  RETURN updated_count;
END $$;

REVOKE ALL ON FUNCTION app.sweep_supply_pool_wave_unlocks()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.sweep_quarterly_seasons_and_supply() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  cur_q_utc timestamp := date_trunc('quarter', now_ts AT TIME ZONE 'UTC');
  next_q_utc timestamp := cur_q_utc + interval '3 months';
  after_q_utc timestamp := cur_q_utc + interval '6 months';
  cur_q_start timestamptz := cur_q_utc AT TIME ZONE 'UTC';
  next_q_start timestamptz := next_q_utc AT TIME ZONE 'UTC';
  after_q_start timestamptz := after_q_utc AT TIME ZONE 'UTC';
  template_row record;
  ended_season record;
  upcoming_season record;
  open_ballot record;
  cutoff_deep date := (now_ts AT TIME ZONE 'UTC')::date - interval '5 years';
  candidates jsonb;
  candidate_count integer;
  manifest jsonb;
  seasons_created integer := 0;
  seasons_finalized integer := 0;
  ballots_opened integer := 0;
  ballots_finalized integer := 0;
  waves_unlocked integer := 0;
  sweep_errors integer := 0;
  added integer := 0;
BEGIN
  -- 1. Advance Wave 2 / Wave 3 unlocks for active wave-gated supply pools.
  waves_unlocked := app.sweep_supply_pool_wave_unlocks();

  -- 2. Ensure current and upcoming quarterly seasons exist.
  SELECT policy_ref, ranking_policy INTO template_row
  FROM app.season
  ORDER BY start_at DESC
  LIMIT 1;

  IF FOUND AND template_row.policy_ref IS NOT NULL AND template_row.ranking_policy IS NOT NULL THEN
    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM cur_q_utc)::bigint,
      extract(quarter FROM cur_q_utc)::bigint,
      cur_q_start,
      next_q_start,
      template_row.policy_ref,
      'active',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;

    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM next_q_utc)::bigint,
      extract(quarter FROM next_q_utc)::bigint,
      next_q_start,
      after_q_start,
      template_row.policy_ref,
      'planned',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;
  END IF;

  -- 3. Finalize ended ranked seasons.
  FOR ended_season IN
    SELECT id FROM app.season
    WHERE end_at <= now_ts AND ranks_finalized_at IS NULL
    ORDER BY start_at ASC
  LOOP
    BEGIN
      PERFORM app.finalize_rank_season(ended_season.id);
      seasons_finalized := seasons_finalized + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'finalize_rank_season(%) failed: % (%)', ended_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 4. Quarter-start activation gate: finalize due quarterly supply BEFORE opening next quarter's ballot.
  FOR open_ballot IN
    SELECT s.id
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE now_ts >= s.start_at
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt done
        WHERE done.principal_key = 'supply-season:' || s.id::text
          AND done.scope = 'supply_ballot_result_v1'
          AND done.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      PERFORM app.finalize_quarterly_supply(open_ballot.id);
      ballots_finalized := ballots_finalized + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'finalize_quarterly_supply(%) failed: % (%)', open_ballot.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 5. Automatically open a supply ballot for upcoming planned seasons inside the exact
  --    current-quarter ballot opening window ([start_at - 3 months, start_at - 168 hours)).
  FOR upcoming_season IN
    SELECT s.id, s.year, s.quarter, s.start_at
    FROM app.season s
    WHERE now_ts >= ((s.start_at AT TIME ZONE 'UTC') - interval '3 months') AT TIME ZONE 'UTC'
      AND now_ts < s.start_at - interval '168 hours'
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt r
        WHERE r.principal_key = 'supply-season:' || s.id::text
          AND r.scope = 'supply_ballot_open_v1'
          AND r.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      SELECT coalesce(jsonb_agg(c.entry ORDER BY c.set_id), '[]'::jsonb) INTO candidates
      FROM (
        SELECT DISTINCT ON (cs.id)
          cs.id AS set_id,
          jsonb_build_object(
            'setId', cs.id::text,
            'slotKind', CASE
              WHEN cs.set_type IN (
                'masters', 'draft_innovation', 'commander', 'funny', 'jumpstart',
                'starter', 'duel_deck', 'box', 'from_the_vault', 'planechase',
                'archenemy', 'spellbook', 'premium_deck', 'arsenal'
              ) THEN 'supplemental'
              WHEN cs.released_at IS NOT NULL AND cs.released_at <= cutoff_deep THEN 'deep_cut'
              ELSE 'premier'
            END,
            'products', jsonb_build_array(
              jsonb_build_object(
                'recipeId', pr.id::text,
                'weight', '1',
                'normalQuantity', '1000',
                'modifierN', '1',
                'modifierD', '1',
                'modifierRef', 'sha256:' || encode(sha256(convert_to('ballot-mod:' || pr.id::text, 'UTF8')), 'hex')
              )
            )
          ) AS entry
        FROM app.card_set cs
        JOIN app.booster_product bp ON bp.set_id = cs.id
        JOIN app.booster_recipe pr
          ON pr.product_id = bp.id
         AND pr.qualified_at IS NOT NULL
         AND pr.opening_qualified_at IS NOT NULL
        WHERE app.catalogue_source_visible(cs.catalogue_receipt_id)
          AND coalesce(cs.set_type, '') NOT IN ('token', 'memorabilia', 'minigame', 'alchemy', 'promo', 'treasure_chest')
          AND NOT EXISTS (
            SELECT 1
            FROM app.season prev
            JOIN app.supply_drop sd ON sd.season_id = prev.id
            WHERE prev.end_at = upcoming_season.start_at
              AND sd.set_id = cs.id
          )
        ORDER BY cs.id, pr.id
      ) c;

      candidate_count := jsonb_array_length(candidates);
      IF candidate_count >= 5 THEN
        manifest := jsonb_build_object(
          'version', 'supply-ballot-v1',
          'supplyCoefficient', '100',
          'sourceRef', 'sha256:' || encode(
            sha256(convert_to('spellwake-ballot:' || upcoming_season.year || 'Q' || upcoming_season.quarter || ':' || candidate_count, 'UTF8')),
            'hex'
          ),
          'tieSeed', encode(
            sha256(convert_to('spellwake-tie:' || upcoming_season.year || 'Q' || upcoming_season.quarter, 'UTF8')),
            'hex'
          ),
          'candidates', candidates
        );
        PERFORM app.open_supply_ballot(upcoming_season.id, manifest);
        ballots_opened := ballots_opened + 1;
      END IF;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'open_supply_ballot(%) failed: % (%)', upcoming_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  RETURN jsonb_build_object(
    'seasonsCreated', seasons_created,
    'seasonsFinalized', seasons_finalized,
    'ballotsOpened', ballots_opened,
    'ballotsFinalized', ballots_finalized,
    'wavesUnlocked', waves_unlocked,
    'errors', sweep_errors
  );
END $$;

-- Helper to resolve the reconcile base URL from Vault (falling back to production Fly).
-- Allows https:// for any host, or http:// strictly for loopback development.
CREATE OR REPLACE FUNCTION app.read_reconcile_base_url() RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  configured text;
BEGIN
  SELECT decrypted_secret INTO configured
  FROM vault.decrypted_secrets
  WHERE name = 'spellwake_api_base_url'
  LIMIT 1;

  IF configured IS NOT NULL AND (
    configured ~ '^https://[A-Za-z0-9._:-]+/?$'
    OR configured ~ '^http://(127\.0\.0\.1|localhost)(:[0-9]{1,5})?/?$'
  ) THEN
    RETURN rtrim(configured, '/');
  END IF;
  RETURN 'https://spellwake-api.fly.dev';
END $$;

REVOKE ALL ON FUNCTION app.read_reconcile_base_url()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.enqueue_automation_sync_wake(p_domains text[]) RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  secret_value text;
BEGIN
  IF p_domains IS NULL OR cardinality(p_domains) = 0 THEN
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
    url := app.read_reconcile_base_url() || '/v1/internal/reconcile',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := jsonb_build_object('domains', to_jsonb(p_domains)),
    timeout_milliseconds := 25000
  );
END $$;

CREATE OR REPLACE FUNCTION app.enqueue_background_reconcile_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  due_domains text[] := ARRAY[]::text[];
  secret_value text;
BEGIN
  PERFORM app.materialize_collection_calendar_horizon(14);
  PERFORM app.sweep_prediction_maintenance(50);
  PERFORM app.sweep_collection_event_lifecycle(0);
  PERFORM app.sweep_unified_event_lifecycle();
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
    url := app.read_reconcile_base_url() || '/v1/internal/reconcile',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := jsonb_build_object('domains', to_jsonb(due_domains)),
    timeout_milliseconds := 25000
  );
END $$;

CREATE OR REPLACE FUNCTION app.enqueue_ops_health_check() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  secret_value text;
BEGIN
  SELECT decrypted_secret INTO secret_value
  FROM vault.decrypted_secrets
  WHERE name = 'spellwake_reconcile_secret'
  LIMIT 1;

  IF secret_value IS NULL OR length(secret_value) < 32 THEN
    RETURN NULL;
  END IF;

  RETURN net.http_post(
    url := app.read_reconcile_base_url() || '/v1/internal/ops-health',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := '{}'::jsonb,
    timeout_milliseconds := 20000
  );
END $$;

-- Periodic Patreon refresh wake helper (only wakes Fly if at least one active linked member exists).
CREATE OR REPLACE FUNCTION app.enqueue_patreon_refresh_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF EXISTS (
    SELECT 1
    FROM app.patreon_membership m
    JOIN app.account a ON a.id = m.account_id
    WHERE a.state = 'active'
      AND m.patreon_user_ref IS NOT NULL
    LIMIT 1
  ) THEN
    RETURN app.enqueue_automation_sync_wake(ARRAY['patreon']);
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.enqueue_patreon_refresh_wake()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

DO $update_cron_schedules$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    -- Retry daily Scryfall prices up to 4 times inside the 12:00-13:00 UTC window.
    PERFORM cron.schedule(
      'spellwake-prices-daily',
      '5,20,35,50 12 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['daily_prices']);$cmd$
    );
    -- Periodic Patreon membership/lapse refresh every 6 hours when members exist.
    PERFORM cron.schedule(
      'spellwake-patreon-refresh-6h',
      '10 */6 * * *',
      $cmd$SELECT app.enqueue_patreon_refresh_wake();$cmd$
    );
  END IF;
END $update_cron_schedules$;

COMMIT;
