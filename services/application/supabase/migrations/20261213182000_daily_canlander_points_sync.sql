-- Move Canadian Highlander points sync to the daily 06:00 UTC AI deck pool wake
-- so points updates are picked up within 24 hours and always publish before
-- `ai_system_pool` evaluates/imports CanLander decks.
BEGIN;

DO $schedule_daily_canlander_points$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-ai-pool-daily',
      '0 6 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['canlander_points', 'ai_system_pool']);$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-weekly-community-rules',
      '0 5 * * 1',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['commander_brackets']);$cmd$
    );
  END IF;
END $schedule_daily_canlander_points$;

COMMIT;
