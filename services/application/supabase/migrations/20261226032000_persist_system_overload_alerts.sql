-- Allow OverloadWatchdog (`system_overload`) alerts to persist in
-- `app.automation_alert_log` so every Fly.io production overload email is
-- auditable in Supabase and surfaces in `app.read_ops_log_feed`.
BEGIN;

ALTER TABLE app.automation_alert_log
  DROP CONSTRAINT IF EXISTS automation_alert_log_alert_kind_check;

ALTER TABLE app.automation_alert_log
  ADD CONSTRAINT automation_alert_log_alert_kind_check
  CHECK (alert_kind IN ('wotc_drift', 'ops_sync_failure', 'system_overload'));

COMMIT;
