-- Ensure the private daily Scryfall price archive bucket exists in hosted
-- Supabase Storage and unschedule retired legacy pg_cron jobs whose target
-- SQL functions were dropped in 20261211001300_drop_unused_legacy_native_functions.sql.
BEGIN;

DO $ensure_price_evidence_bucket$
BEGIN
  IF to_regclass('storage.buckets') IS NOT NULL THEN
    INSERT INTO storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
    VALUES (
      'spellwake-evidence',
      'spellwake-evidence',
      false,
      NULL,
      ARRAY['application/json', 'application/gzip']
    )
    ON CONFLICT (id) DO UPDATE
    SET
      public = false,
      allowed_mime_types = ARRAY['application/json', 'application/gzip'];
  END IF;
END $ensure_price_evidence_bucket$;

DO $unschedule_retired_cron_jobs$
DECLARE
  v_job_id bigint;
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.unschedule(bigint)') IS NOT NULL THEN
    FOR v_job_id IN
      SELECT jobid
      FROM cron.job
      WHERE jobname IN (
        'spellwake-room-countdown-dispatch',
        'spellwake-eight-format-pilot-worker-wake',
        'spellwake-commander-worker-wake'
      )
    LOOP
      PERFORM cron.unschedule(v_job_id);
    END LOOP;
  END IF;
END $unschedule_retired_cron_jobs$;

DO $clear_retired_cron_incidents$
BEGIN
  IF to_regclass('app.ops_incident_state') IS NOT NULL THEN
    UPDATE app.ops_incident_state
    SET
      status = 'healthy',
      consecutive_failures = 0,
      last_error = NULL,
      emailed = false,
      emailed_kind = 'recovered',
      opened_at = NULL,
      updated_at = now()
    WHERE component_key IN (
      'cron:spellwake-room-countdown-dispatch',
      'cron:spellwake-eight-format-pilot-worker-wake',
      'cron:spellwake-commander-worker-wake'
    )
      AND status <> 'healthy';
  END IF;
END $clear_retired_cron_incidents$;

COMMIT;
