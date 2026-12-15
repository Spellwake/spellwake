-- Centralized operational telemetry & daily digest infrastructure:
--   1. app.read_event_attendance_report(p_days): scheduled tournament attendance,
--      fired vs canceled rates, and per-slot / per-format averages.
--   2. app.read_ops_log_feed(p_hours, p_limit): unified chronological feed across
--      ops_incident_state, automation_alert_log, automation_sync_state,
--      cron.job_run_details, and bug_reports.
--   3. app.enqueue_daily_ops_digest() + daily pg_cron job (13:00 UTC / 8 AM EST)
--      waking POST /v1/internal/ops-health with {"dailyDigest": true}.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Scheduled Event Attendance Telemetry RPC (service_role only)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_event_attendance_report(p_days integer DEFAULT 7)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $$
DECLARE
  v_days integer := greatest(1, least(coalesce(p_days, 7), 90));
  v_since timestamptz := clock_timestamp() - make_interval(days => v_days);
  v_now timestamptz := clock_timestamp();
  v_summary jsonb;
  v_by_slot jsonb;
  v_unfired_slots jsonb;
  v_by_format jsonb;
BEGIN
  WITH window_occ AS (
    SELECT
      o.id,
      coalesce(s.slot_key, split_part(o.idempotency_key, ':', 1)) AS slot_key,
      o.title,
      o.format_key,
      coalesce(o.flight_label, '') AS flight_label,
      o.starts_at,
      o.state AS occ_state,
      e.id AS event_id,
      e.state AS event_state,
      coalesce((
        SELECT count(*)::integer
        FROM app.event_participant ep
        WHERE ep.event_id = e.id
          AND ep.controller_kind = 'human'
          AND NOT ep.dropped
      ), 0) AS human_players
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.collection_event_schedule s ON s.id = o.schedule_id
    LEFT JOIN app.event e
      ON e.id = o.unified_event_id
      OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
    WHERE o.starts_at >= v_since
      AND o.starts_at <= v_now
  ),
  unique_humans AS (
    SELECT count(DISTINCT ep.account_id)::integer AS cnt
    FROM window_occ w
    JOIN app.event_participant ep ON ep.event_id = w.event_id
    WHERE ep.controller_kind = 'human'
      AND NOT ep.dropped
      AND ep.account_id IS NOT NULL
  )
  SELECT jsonb_build_object(
    'totalOccurrences', count(*)::integer,
    'firedCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
    )::integer,
    'canceledCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) = 'canceled'
    )::integer,
    'totalHumanEntrants', coalesce(sum(human_players), 0)::integer,
    'uniqueHumanAccounts', (SELECT cnt FROM unique_humans),
    'avgPlayersPerFired', coalesce(
      round(
        avg(human_players) FILTER (
          WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
        ),
        2
      ),
      0
    )
  )
  INTO v_summary
  FROM window_occ;

  WITH window_occ AS (
    SELECT
      coalesce(s.slot_key, split_part(o.idempotency_key, ':', 1)) AS slot_key,
      o.title,
      o.format_key,
      o.starts_at,
      o.state AS occ_state,
      e.state AS event_state,
      coalesce((
        SELECT count(*)::integer
        FROM app.event_participant ep
        WHERE ep.event_id = e.id
          AND ep.controller_kind = 'human'
          AND NOT ep.dropped
      ), 0) AS human_players
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.collection_event_schedule s ON s.id = o.schedule_id
    LEFT JOIN app.event e
      ON e.id = o.unified_event_id
      OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
    WHERE o.starts_at >= v_since
      AND o.starts_at <= v_now
  ),
  grouped AS (
    SELECT
      slot_key,
      max(title) AS title,
      max(format_key) AS format_key,
      to_char(max(starts_at) AT TIME ZONE 'America/New_York', 'Dy FMHH12:MI AM') || ' ET' AS time_et,
      count(*)::integer AS occurrences,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
      )::integer AS fired,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) = 'canceled'
      )::integer AS canceled,
      coalesce(sum(human_players), 0)::integer AS total_players,
      coalesce(round(avg(human_players), 2), 0) AS avg_players,
      coalesce(max(human_players), 0)::integer AS max_players
    FROM window_occ
    GROUP BY slot_key
    ORDER BY total_players DESC, fired DESC, slot_key ASC
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'slotKey', slot_key,
    'title', title,
    'formatKey', format_key,
    'timeEt', time_et,
    'occurrences', occurrences,
    'fired', fired,
    'canceled', canceled,
    'totalPlayers', total_players,
    'avgPlayers', avg_players,
    'maxPlayers', max_players
  )), '[]'::jsonb)
  INTO v_by_slot
  FROM grouped;

  SELECT coalesce(jsonb_agg(slot_row ORDER BY (slot_row->>'canceled')::integer DESC, (slot_row->>'totalPlayers')::integer ASC, slot_row->>'slotKey' ASC), '[]'::jsonb)
  INTO v_unfired_slots
  FROM jsonb_array_elements(coalesce(v_by_slot, '[]'::jsonb)) AS slot_row
  WHERE (slot_row->>'fired')::integer = 0
     OR (slot_row->>'canceled')::integer > 0;

  WITH window_occ AS (
    SELECT
      o.format_key,
      o.state AS occ_state,
      e.state AS event_state,
      coalesce((
        SELECT count(*)::integer
        FROM app.event_participant ep
        WHERE ep.event_id = e.id
          AND ep.controller_kind = 'human'
          AND NOT ep.dropped
      ), 0) AS human_players
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.event e
      ON e.id = o.unified_event_id
      OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
    WHERE o.starts_at >= v_since
      AND o.starts_at <= v_now
  ),
  grouped AS (
    SELECT
      format_key,
      count(*)::integer AS occurrences,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
      )::integer AS fired,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) = 'canceled'
      )::integer AS canceled,
      coalesce(sum(human_players), 0)::integer AS total_players,
      coalesce(round(avg(human_players), 2), 0) AS avg_players
    FROM window_occ
    GROUP BY format_key
    ORDER BY total_players DESC, fired DESC, format_key ASC
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'formatKey', format_key,
    'occurrences', occurrences,
    'fired', fired,
    'canceled', canceled,
    'totalPlayers', total_players,
    'avgPlayers', avg_players
  )), '[]'::jsonb)
  INTO v_by_format
  FROM grouped;

  RETURN jsonb_build_object(
    'generatedAt', v_now,
    'windowDays', v_days,
    'summary', coalesce(v_summary, '{}'::jsonb),
    'bySlot', coalesce(v_by_slot, '[]'::jsonb),
    'unfiredSlots', coalesce(v_unfired_slots, '[]'::jsonb),
    'byFormat', coalesce(v_by_format, '[]'::jsonb)
  );
END;
$$;

REVOKE ALL ON FUNCTION app.read_event_attendance_report(integer) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_event_attendance_report(integer) TO service_role;

-- ---------------------------------------------------------------------------
-- 1b. Platform Growth & Match Activity Telemetry RPC (service_role only)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_platform_activity_report(p_days integer DEFAULT 7)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $$
DECLARE
  v_days integer := greatest(1, least(coalesce(p_days, 7), 90));
  v_since timestamptz := clock_timestamp() - make_interval(days => v_days);
  v_now timestamptz := clock_timestamp();
  v_total_accounts integer := 0;
  v_new_signups integer := 0;
  v_active_accounts integer := 0;
  v_completed_matches integer := 0;
  v_competitive_matches integer := 0;
BEGIN
  SELECT
    count(*) FILTER (WHERE a.state = 'active')::integer,
    count(*) FILTER (WHERE a.created_at >= v_since AND a.state <> 'deleted')::integer
  INTO v_total_accounts, v_new_signups
  FROM app.account a;

  WITH active_ids AS (
    SELECT gp.account_id
    FROM app.game_participation gp
    WHERE gp.completed_at >= v_since
    UNION
    SELECT ep.account_id
    FROM app.event_participant ep
    WHERE ep.joined_at >= v_since
      AND ep.controller_kind = 'human'
      AND ep.account_id IS NOT NULL
    UNION
    SELECT lo.actor_account_id AS account_id
    FROM app.ledger_operation lo
    WHERE lo.created_at >= v_since
      AND lo.actor_account_id IS NOT NULL
  )
  SELECT count(DISTINCT account_id)::integer
  INTO v_active_accounts
  FROM active_ids;

  SELECT
    count(*)::integer,
    count(*) FILTER (WHERE mr.ranking_format_id IS NOT NULL)::integer
  INTO v_completed_matches, v_competitive_matches
  FROM app.match_result mr
  WHERE mr.committed_at >= v_since;

  RETURN jsonb_build_object(
    'generatedAt', v_now,
    'windowDays', v_days,
    'totalActiveAccounts', coalesce(v_total_accounts, 0),
    'newSignups', coalesce(v_new_signups, 0),
    'activeAccounts', coalesce(v_active_accounts, 0),
    'completedMatches', coalesce(v_completed_matches, 0),
    'competitiveMatches', coalesce(v_competitive_matches, 0)
  );
END;
$$;

REVOKE ALL ON FUNCTION app.read_platform_activity_report(integer) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_platform_activity_report(integer) TO service_role;

-- ---------------------------------------------------------------------------
-- 2. Centralized Operational Log Feed RPC (service_role only)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_ops_log_feed(
  p_hours integer DEFAULT 24,
  p_limit integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $$
DECLARE
  v_hours integer := greatest(1, least(coalesce(p_hours, 24), 720));
  v_limit integer := greatest(1, least(coalesce(p_limit, 100), 500));
  v_since timestamptz := clock_timestamp() - make_interval(hours => v_hours);
  v_entries jsonb;
  v_counts jsonb;
  v_cron_entries jsonb := '[]'::jsonb;
BEGIN
  IF to_regclass('cron.job_run_details') IS NOT NULL AND to_regclass('cron.job') IS NOT NULL THEN
    EXECUTE $q$
      SELECT coalesce(jsonb_agg(jsonb_build_object(
        'occurred_at', coalesce(r.end_time, r.start_time),
        'source', 'pg_cron',
        'severity', 'critical',
        'title', coalesce(j.jobname, 'job#' || r.jobid::text),
        'message', coalesce(r.return_message, r.status),
        'metadata', jsonb_build_object('jobId', r.jobid, 'status', r.status)
      )), '[]'::jsonb)
      FROM cron.job_run_details r
      LEFT JOIN cron.job j ON j.jobid = r.jobid
      WHERE coalesce(r.end_time, r.start_time) >= $1
        AND lower(coalesce(r.status, '')) <> 'succeeded'
    $q$
    INTO v_cron_entries
    USING v_since;
  END IF;

  WITH unified AS (
    -- Active or recently updated incidents
    SELECT
      i.updated_at AS occurred_at,
      'ops_incident'::text AS source,
      CASE WHEN i.status = 'failing' THEN i.severity ELSE 'info' END AS severity,
      coalesce(nullif(btrim(i.title), ''), i.component_key) AS title,
      coalesce(i.last_error, 'status: ' || i.status) AS message,
      jsonb_build_object(
        'componentKey', i.component_key,
        'status', i.status,
        'consecutiveFailures', i.consecutive_failures,
        'emailed', i.emailed
      ) AS metadata
    FROM app.ops_incident_state i
    WHERE i.status = 'failing' OR i.updated_at >= v_since

    UNION ALL

    -- Deduplicated alert history
    SELECT
      a.created_at AS occurred_at,
      'automation_alert'::text AS source,
      a.severity,
      a.title,
      coalesce(a.details->>'summary', a.alert_kind) AS message,
      jsonb_build_object(
        'alertKind', a.alert_kind,
        'fingerprint', a.fingerprint,
        'githubIssueNumber', a.github_issue_number,
        'resendEmailId', a.resend_email_id,
        'resolvedAt', a.resolved_at
      ) AS metadata
    FROM app.automation_alert_log a
    WHERE a.created_at >= v_since

    UNION ALL

    -- Failing or recently run sync domains
    SELECT
      coalesce(s.last_attempt_at, s.updated_at) AS occurred_at,
      'sync_domain'::text AS source,
      CASE
        WHEN s.consecutive_failures >= 2 THEN 'critical'
        WHEN s.consecutive_failures = 1 THEN 'warning'
        ELSE 'info'
      END AS severity,
      'sync:' || s.domain AS title,
      coalesce(s.last_error, 'ok (consecutive_failures=0)') AS message,
      jsonb_build_object(
        'domain', s.domain,
        'consecutiveFailures', s.consecutive_failures,
        'lastSuccessAt', s.last_success_at
      ) AS metadata
    FROM app.automation_sync_state s
    WHERE s.consecutive_failures > 0
       OR coalesce(s.last_attempt_at, s.updated_at) >= v_since

    UNION ALL

    -- Failed pg_cron runs in window (when pg_cron is installed)
    SELECT
      (c->>'occurred_at')::timestamptz AS occurred_at,
      c->>'source' AS source,
      c->>'severity' AS severity,
      c->>'title' AS title,
      c->>'message' AS message,
      c->'metadata' AS metadata
    FROM jsonb_array_elements(v_cron_entries) AS c

    UNION ALL

    -- Player-submitted bug reports
    SELECT
      b.created_at AS occurred_at,
      'bug_report'::text AS source,
      CASE WHEN b.status = 'open' THEN 'warning' ELSE 'info' END AS severity,
      '[' || b.category || '] ' || coalesce(nullif(btrim(b.route), ''), 'app') AS title,
      left(b.description, 280) AS message,
      jsonb_build_object(
        'id', b.id,
        'category', b.category,
        'status', b.status,
        'githubIssueNumber', b.github_issue_number
      ) AS metadata
    FROM app.bug_reports b
    WHERE b.created_at >= v_since
  ),
  ordered AS (
    SELECT *
    FROM unified
    ORDER BY occurred_at DESC
    LIMIT v_limit
  )
  SELECT
    coalesce(jsonb_agg(jsonb_build_object(
      'timestamp', occurred_at,
      'source', source,
      'severity', severity,
      'title', title,
      'message', message,
      'metadata', metadata
    )), '[]'::jsonb),
    jsonb_build_object(
      'total', count(*)::integer,
      'critical', count(*) FILTER (WHERE severity = 'critical')::integer,
      'warning', count(*) FILTER (WHERE severity = 'warning')::integer,
      'bugReports', count(*) FILTER (WHERE source = 'bug_report')::integer,
      'cronFailures', count(*) FILTER (WHERE source = 'pg_cron')::integer
    )
  INTO v_entries, v_counts
  FROM ordered;

  RETURN jsonb_build_object(
    'generatedAt', clock_timestamp(),
    'windowHours', v_hours,
    'counts', coalesce(v_counts, '{}'::jsonb),
    'entries', coalesce(v_entries, '[]'::jsonb)
  );
END;
$$;

REVOKE ALL ON FUNCTION app.read_ops_log_feed(integer, integer) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_ops_log_feed(integer, integer) TO service_role;

-- ---------------------------------------------------------------------------
-- 3. Daily Ops & Attendance Digest Wakeup via pg_cron (13:00 UTC = 8 AM EST)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.enqueue_daily_ops_digest()
RETURNS bigint
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $$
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
    body := '{"dailyDigest":true}'::jsonb,
    timeout_milliseconds := 20000
  );
END;
$$;

REVOKE ALL ON FUNCTION app.enqueue_daily_ops_digest() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.enqueue_daily_ops_digest() TO service_role;

DO $$
DECLARE
  existing_job_id bigint;
BEGIN
  IF to_regclass('cron.job') IS NULL THEN
    RETURN;
  END IF;

  SELECT jobid INTO existing_job_id
  FROM cron.job
  WHERE jobname = 'spellwake_daily_ops_digest'
  LIMIT 1;

  IF existing_job_id IS NOT NULL THEN
    PERFORM cron.unschedule(existing_job_id);
  END IF;

  PERFORM cron.schedule(
    'spellwake_daily_ops_digest',
    '0 13 * * *',
    $cron$SELECT app.enqueue_daily_ops_digest();$cron$
  );
END;
$$;

COMMIT;
