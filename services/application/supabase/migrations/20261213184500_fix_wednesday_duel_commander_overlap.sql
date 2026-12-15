-- Fix Wednesday Duel Commander overlapping open windows:
--   - `wed-duel-commander-eu` previously collided with `wed-commander-b3-eu` (Europe/Berlin Wed 19:00 / 13:00 ET).
--     Move to Europe/Berlin Wed 18:00 (17:00 UTC / 12:00 ET / 6 PM Berlin / 5 PM London).
--   - `wed-duel-commander-na` previously collided with `wed-penny-na` (America/New_York Wed 21:00 / 21:00 ET).
--     Move to America/New_York Wed 19:00 (Thu 00:00 UTC / 19:00 ET / 4 PM PT).
-- Enforce unique enabled `(anchor_tz, anchor_weekday, anchor_hour)` so two core slots can never
-- be double-booked at the same anchor time again, then re-materialize the upcoming 14-day horizon.
BEGIN;

UPDATE app.collection_event_schedule
SET weekday = 2,
    utc_hour = 17,
    anchor_tz = 'Europe/Berlin',
    anchor_weekday = 2,
    anchor_hour = 18
WHERE slot_key = 'wed-duel-commander-eu';

UPDATE app.collection_event_schedule
SET weekday = 3,
    utc_hour = 0,
    anchor_tz = 'America/New_York',
    anchor_weekday = 2,
    anchor_hour = 19
WHERE slot_key = 'wed-duel-commander-na';

CREATE UNIQUE INDEX IF NOT EXISTS collection_event_schedule_enabled_anchor_unique
  ON app.collection_event_schedule (
    anchor_tz,
    coalesce(anchor_weekday, weekday),
    coalesce(anchor_hour, utc_hour)
  )
  WHERE enabled;

-- Remove unstarted future occurrences for the moved slots so re-materialization writes the fixed times.
DELETE FROM app.collection_scheduled_occurrence
WHERE state = 'scheduled'
  AND starts_at >= clock_timestamp()
  AND limited_event_id IS NULL
  AND swiss_tournament_id IS NULL
  AND (
    idempotency_key LIKE 'wed-duel-commander-eu:%'
    OR idempotency_key LIKE 'wed-duel-commander-na:%'
  );

SELECT app.materialize_collection_calendar_horizon(14);

-- Fail-closed check: verify zero overlapping non-canceled future scheduled occurrences (< 30 min apart).
DO $verify_no_calendar_overlaps$
DECLARE
  v_overlap_count integer := 0;
BEGIN
  WITH future_slots AS (
    SELECT id, idempotency_key, starts_at
    FROM app.collection_scheduled_occurrence
    WHERE starts_at >= clock_timestamp()
      AND state <> 'canceled'
  )
  SELECT count(*)::integer INTO v_overlap_count
  FROM future_slots a
  JOIN future_slots b
    ON a.id < b.id
   AND abs(extract(epoch FROM (a.starts_at - b.starts_at))) < 1800
   AND a.idempotency_key <> 'open:' || b.idempotency_key
   AND b.idempotency_key <> 'open:' || a.idempotency_key;

  IF v_overlap_count > 0 THEN
    RAISE EXCEPTION USING
      ERRCODE = '23514',
      MESSAGE = format('calendar still has %s overlapping upcoming scheduled event pair(s)', v_overlap_count);
  END IF;
END $verify_no_calendar_overlaps$;

NOTIFY pgrst, 'reload schema';
COMMIT;
