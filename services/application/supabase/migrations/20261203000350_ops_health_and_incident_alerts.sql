-- Castable/StopDot-style production ops health monitor & incident lifecycle state.
--
-- Tracks per-component incident state (`app.ops_incident_state`) so every failing
-- component (e.g. `username_moderation_llm`, `sync:*`, `cron:*`) sends:
--   1. One opening email (`[Spellwake ALERT]`) when consecutive failures reach threshold
--   2. One reminder email every 6 hours while still failing (`[Spellwake STILL FAILING]`)
--   3. One recovery email (`[Spellwake RECOVERED]`) once an emailed incident returns to healthy
--   4. Un-emailed single-check blips close silently.
--
-- Also schedules a 5-minute `pg_cron` health sweep calling
-- `POST /v1/internal/ops-health` authenticated with `spellwake_reconcile_secret`.
BEGIN;

CREATE TABLE IF NOT EXISTS app.ops_incident_state (
  component_key text PRIMARY KEY CHECK (length(btrim(component_key)) BETWEEN 1 AND 128),
  status text NOT NULL DEFAULT 'healthy' CHECK (status IN ('healthy', 'failing')),
  severity text NOT NULL DEFAULT 'warning' CHECK (severity IN ('info', 'warning', 'critical')),
  title text NOT NULL DEFAULT '' CHECK (length(title) <= 240),
  last_error text CHECK (last_error IS NULL OR length(last_error) <= 1000),
  consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
  opened_at timestamptz,
  last_seen_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  last_emailed_at timestamptz,
  emailed boolean NOT NULL DEFAULT false,
  emailed_kind text CHECK (emailed_kind IS NULL OR emailed_kind IN ('alert', 'reminder', 'recovered')),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.ops_incident_state ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ops_incident_state FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.ops_incident_state FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Record a healthy or failing signal for a named component and compute whether an
-- opening alert, 6-hour reminder, or recovery email should be sent.
CREATE OR REPLACE FUNCTION app.record_ops_component_signal(
  p_component_key text,
  p_ok boolean,
  p_severity text DEFAULT 'warning',
  p_title text DEFAULT '',
  p_error text DEFAULT NULL,
  p_min_failures integer DEFAULT 1,
  p_reminder_hours integer DEFAULT 6
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  key_clean text := btrim(coalesce(p_component_key, ''));
  sev_clean text := CASE
    WHEN p_severity IN ('info', 'warning', 'critical') THEN p_severity
    ELSE 'warning'
  END;
  title_clean text := left(btrim(coalesce(p_title, '')), 240);
  err_clean text := CASE
    WHEN p_error IS NULL THEN NULL
    ELSE left(btrim(p_error), 1000)
  END;
  min_fail integer := greatest(1, coalesce(p_min_failures, 1));
  rem_hours integer := greatest(1, coalesce(p_reminder_hours, 6));
  cur app.ops_incident_state;
  action text := 'none';
  fingerprint text := '';
  next_failures integer := 0;
  next_opened timestamptz;
BEGIN
  IF key_clean = '' OR length(key_clean) > 128 THEN
    RAISE EXCEPTION 'invalid component_key';
  END IF;

  INSERT INTO app.ops_incident_state (component_key, status, severity, title, last_seen_at, updated_at)
  VALUES (key_clean, 'healthy', sev_clean, title_clean, now_ts, now_ts)
  ON CONFLICT (component_key) DO NOTHING;

  SELECT * INTO cur
  FROM app.ops_incident_state
  WHERE component_key = key_clean
  FOR UPDATE;

  IF coalesce(p_ok, false) THEN
    IF cur.emailed THEN
      action := 'recovered';
      fingerprint := format(
        'ops:%s:recovered:%s',
        key_clean,
        to_char(coalesce(cur.opened_at, now_ts) AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
      );
    END IF;

    UPDATE app.ops_incident_state
    SET
      status = 'healthy',
      last_error = NULL,
      consecutive_failures = 0,
      opened_at = NULL,
      last_seen_at = now_ts,
      updated_at = now_ts
    WHERE component_key = key_clean;

    RETURN jsonb_build_object(
      'action', action,
      'fingerprint', fingerprint,
      'componentKey', key_clean,
      'severity', cur.severity,
      'title', CASE WHEN title_clean <> '' THEN title_clean ELSE cur.title END,
      'error', NULL,
      'consecutiveFailures', 0,
      'openedAt', CASE
        WHEN cur.opened_at IS NOT NULL THEN to_char(cur.opened_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
        ELSE NULL
      END
    );
  END IF;

  next_failures := cur.consecutive_failures + 1;
  next_opened := coalesce(cur.opened_at, now_ts);

  UPDATE app.ops_incident_state
  SET
    status = 'failing',
    severity = sev_clean,
    title = CASE WHEN title_clean <> '' THEN title_clean ELSE cur.title END,
    last_error = err_clean,
    consecutive_failures = next_failures,
    opened_at = next_opened,
    last_seen_at = now_ts,
    updated_at = now_ts
  WHERE component_key = key_clean;

  IF next_failures >= min_fail THEN
    IF NOT cur.emailed THEN
      action := 'alert';
      fingerprint := format(
        'ops:%s:alert:%s',
        key_clean,
        to_char(next_opened AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
      );
    ELSIF cur.last_emailed_at IS NULL
       OR (now_ts - cur.last_emailed_at) >= make_interval(hours => rem_hours) THEN
      action := 'reminder';
      fingerprint := format(
        'ops:%s:reminder:%s',
        key_clean,
        to_char(date_trunc('hour', now_ts AT TIME ZONE 'UTC'), 'YYYY-MM-DD"T"HH24')
      );
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'action', action,
    'fingerprint', fingerprint,
    'componentKey', key_clean,
    'severity', sev_clean,
    'title', CASE WHEN title_clean <> '' THEN title_clean ELSE cur.title END,
    'error', err_clean,
    'consecutiveFailures', next_failures,
    'openedAt', to_char(next_opened AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
  );
END $$;

-- Persist delivery acknowledgement once Resend accepts the alert/reminder/recovery email.
CREATE OR REPLACE FUNCTION app.mark_ops_incident_emailed(
  p_component_key text,
  p_emailed_kind text
) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
BEGIN
  IF p_emailed_kind NOT IN ('alert', 'reminder', 'recovered') THEN
    RETURN false;
  END IF;

  UPDATE app.ops_incident_state
  SET
    emailed = (p_emailed_kind <> 'recovered'),
    emailed_kind = p_emailed_kind,
    last_emailed_at = now_ts,
    updated_at = now_ts
  WHERE component_key = btrim(coalesce(p_component_key, ''));

  RETURN FOUND;
END $$;

-- Read a unified snapshot of sync domain health, recent pg_cron failures, and active incidents.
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
      SELECT DISTINCT ON (j.jobid)
        j.jobname,
        d.status,
        d.return_message,
        d.end_time
      FROM cron.job j
      JOIN cron.job_run_details d ON d.jobid = j.jobid
      WHERE j.active = true
        AND d.end_time IS NOT NULL
      ORDER BY j.jobid, d.end_time DESC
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
    url := 'https://spellwake-api.fly.dev/v1/internal/ops-health',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := '{}'::jsonb,
    timeout_milliseconds := 20000
  );
END $$;

REVOKE ALL ON FUNCTION
  app.record_ops_component_signal(text, boolean, text, text, text, integer, integer),
  app.mark_ops_incident_emailed(text, text),
  app.read_ops_health_snapshot(),
  app.enqueue_ops_health_check()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.record_ops_component_signal(text, boolean, text, text, text, integer, integer),
  app.mark_ops_incident_emailed(text, text),
  app.read_ops_health_snapshot()
TO service_role;

DO $schedule_ops_health$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-ops-health-5m',
      '*/5 * * * *',
      $cmd$SELECT app.enqueue_ops_health_check();$cmd$
    );
  END IF;
END $schedule_ops_health$;

COMMIT;
