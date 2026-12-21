-- Eliminate idle Postgres CPU spin caused by:
-- 1. Unconditional `app.materialize_collection_calendar_horizon(14)` inside the
--    high-frequency `app.sweep_scheduled_events_service` (5s) and
--    `app.enqueue_background_reconcile_wake` (30s) loops. Gate horizon
--    materialization on a fast indexed check (`starts_at > now() + 12 days`),
--    preserving blank-slate auto-seeding while letting `spellwake-calendar-daily`
--    handle routine daily refreshes.
-- 2. Full-table sort over 160k+ `cron.job_run_details` rows in
--    `app.read_ops_health_snapshot()`. Replace `DISTINCT ON ... ORDER BY end_time`
--    with a `GROUP BY jobid` max(runid) primary-key lookup, reschedule
--    `spellwake-background-reconcile` from 30s to 1m, and prune
--    `cron.job_run_details` hourly beyond 24h while preserving each job's latest run.

BEGIN;

-- 1. Guard calendar horizon materialization in `app.sweep_scheduled_events_service`.
CREATE OR REPLACE FUNCTION app.sweep_scheduled_events_service(
  p_commander_release uuid DEFAULT NULL,
  p_commander_legality uuid DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_calendar jsonb := '0'::jsonb;
  v_collection jsonb := '{}'::jsonb;
  v_unified jsonb := '{}'::jsonb;
BEGIN
  IF p_commander_release IS NOT NULL AND p_commander_legality IS NOT NULL THEN
    PERFORM set_config('app.commander_release_pin', p_commander_release::text, true);
    PERFORM set_config('app.commander_legality_pin', p_commander_legality::text, true);
  ELSE
    PERFORM set_config('app.commander_release_pin', '', true);
    PERFORM set_config('app.commander_legality_pin', '', true);
  END IF;

  IF NOT EXISTS (
    SELECT 1
    FROM app.collection_scheduled_occurrence
    WHERE starts_at > now() + interval '12 days'
  ) THEN
    v_calendar := to_jsonb(app.materialize_collection_calendar_horizon(14));
  END IF;

  v_collection := app.sweep_collection_event_lifecycle(0);
  v_unified := app.sweep_unified_event_lifecycle();
  PERFORM app.sweep_tournament_lifecycle();

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'calendar', v_calendar,
      'collection', v_collection,
      'unified', v_unified
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_scheduled_events_service(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sweep_scheduled_events_service(uuid, uuid) TO service_role;

-- 2. Guard calendar horizon materialization in `app.enqueue_background_reconcile_wake`.
CREATE OR REPLACE FUNCTION app.enqueue_background_reconcile_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  due_domains text[] := ARRAY[]::text[];
  secret_value text;
BEGIN
  IF NOT EXISTS (
    SELECT 1
    FROM app.collection_scheduled_occurrence
    WHERE starts_at > now() + interval '12 days'
  ) THEN
    PERFORM app.materialize_collection_calendar_horizon(14);
  END IF;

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

REVOKE ALL ON FUNCTION app.enqueue_background_reconcile_wake()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 3. Avoid full-table text sort over `cron.job_run_details` in `app.read_ops_health_snapshot`.
CREATE OR REPLACE FUNCTION app.read_ops_health_snapshot() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  sync_rows jsonb := '[]'::jsonb;
  cron_rows jsonb := '[]'::jsonb;
  incident_rows jsonb := '[]'::jsonb;
BEGIN
  IF to_regclass('app.automation_sync_state') IS NOT NULL THEN
    SELECT coalesce(jsonb_agg(jsonb_build_object(
      'domain', s.domain,
      'consecutiveFailures', s.consecutive_failures,
      'lastError', s.last_error,
      'lastSuccessAt', CASE
        WHEN s.last_success_at IS NOT NULL THEN to_char(s.last_success_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
        ELSE NULL
      END,
      'lastAttemptAt', CASE
        WHEN s.last_attempt_at IS NOT NULL THEN to_char(s.last_attempt_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
        ELSE NULL
      END
    ) ORDER BY s.domain ASC), '[]'::jsonb)
    INTO sync_rows
    FROM app.automation_sync_state s;
  END IF;

  IF to_regclass('cron.job') IS NOT NULL AND to_regclass('cron.job_run_details') IS NOT NULL THEN
    SELECT coalesce(jsonb_agg(jsonb_build_object(
      'jobName', latest.jobname,
      'status', latest.status,
      'returnMessage', left(coalesce(latest.return_message, ''), 500),
      'endTime', CASE
        WHEN latest.end_time IS NOT NULL THEN to_char(latest.end_time AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
        ELSE NULL
      END
    ) ORDER BY latest.jobname ASC), '[]'::jsonb)
    INTO cron_rows
    FROM (
      SELECT
        j.jobname,
        d.status,
        d.return_message,
        d.end_time
      FROM cron.job j
      JOIN (
        SELECT jobid, max(runid) AS max_runid
        FROM cron.job_run_details
        WHERE end_time IS NOT NULL
        GROUP BY jobid
      ) latest_id ON latest_id.jobid = j.jobid
      JOIN cron.job_run_details d ON d.runid = latest_id.max_runid
      WHERE j.active = true
    ) latest;
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'componentKey', i.component_key,
    'status', i.status,
    'severity', i.severity,
    'title', i.title,
    'lastError', i.last_error,
    'consecutiveFailures', i.consecutive_failures,
    'emailed', i.emailed,
    'openedAt', CASE
      WHEN i.opened_at IS NOT NULL THEN to_char(i.opened_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
      ELSE NULL
    END,
    'lastEmailedAt', CASE
      WHEN i.last_emailed_at IS NOT NULL THEN to_char(i.last_emailed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
      ELSE NULL
    END
  ) ORDER BY i.component_key ASC), '[]'::jsonb)
  INTO incident_rows
  FROM app.ops_incident_state i;

  RETURN jsonb_build_object(
    'syncDomains', sync_rows,
    'cronJobs', cron_rows,
    'incidents', incident_rows
  );
END $$;

REVOKE ALL ON FUNCTION app.read_ops_health_snapshot()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_ops_health_snapshot() TO service_role;

-- 4. Keep `cron.job_run_details` compact (hourly prune > 24h while preserving each
--    job's latest completed run) and ease `spellwake-background-reconcile` from 30s to 1m.
DO $cron_hygiene$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-background-reconcile',
      '* * * * *',
      $cmd$SELECT app.enqueue_background_reconcile_wake();$cmd$
    );

    PERFORM cron.schedule(
      'spellwake-prune-cron-run-details',
      '17 * * * *',
      $prune$DELETE FROM cron.job_run_details d
      WHERE d.end_time < now() - interval '24 hours'
        AND d.runid NOT IN (
          SELECT max(runid)
          FROM cron.job_run_details
          WHERE end_time IS NOT NULL
          GROUP BY jobid
        );$prune$
    );
  END IF;

  IF to_regclass('cron.job_run_details') IS NOT NULL THEN
    DELETE FROM cron.job_run_details d
    WHERE d.end_time < now() - interval '24 hours'
      AND d.runid NOT IN (
        SELECT max(runid)
        FROM cron.job_run_details
        WHERE end_time IS NOT NULL
        GROUP BY jobid
      );
  END IF;
END $cron_hygiene$;

NOTIFY pgrst, 'reload schema';

COMMIT;
