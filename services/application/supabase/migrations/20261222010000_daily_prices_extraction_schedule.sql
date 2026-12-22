-- Extend `spellwake-prices-daily` into the 13:00-14:00 UTC extraction window.
-- Scryfall `all_cards` acquisition runs inside 12:00-13:00 UTC (`collect_slot`),
-- while `read_prediction_extraction_page` / `record_prediction_observation` enforce
-- `clock_timestamp() >= app.price_slot_start(p_slot) + interval '1 hour'` (13:00 UTC).
-- Scheduling wakes in both hours 12 and 13 lets collection complete and retry inside
-- 12:00-12:59 UTC and lets extraction drain after the 13:00 UTC acceptance cutoff.
BEGIN;

DO $update_daily_prices_cron$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-prices-daily',
      '5,20,35,50 12,13 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['daily_prices']);$cmd$
    );
  END IF;
END $update_daily_prices_cron$;

COMMIT;
