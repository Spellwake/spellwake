-- Lower automated Collection Play event minimum player thresholds so weekly and
-- niche format flights fire reliably:
--   - Constructed Swiss, Commander, and Sealed: min_players = 4
--   - Booster Draft (Keeper, Phantom, Flashback, Chaos, Historical, Weird): min_players = 6
-- Preserves variant-specific minimums (Emperor = 6, Kingdoms = 5, 2HG = 4) and
-- re-materializes unjoined future occurrences so the live calendar reflects them.

BEGIN;

UPDATE app.collection_event_schedule
SET min_players = CASE
  WHEN format_key = 'draft' THEN 6
  ELSE 4
END
WHERE min_players = 8;

UPDATE app.collection_wildcard_pool
SET min_players = CASE
  WHEN format_key = 'draft' THEN 6
  ELSE 4
END
WHERE min_players = 8;

-- Update unjoined future scheduled events & re-materialize the 35-day horizon.
DELETE FROM app.collection_scheduled_occurrence o
WHERE o.starts_at > clock_timestamp()
  AND o.state = 'scheduled'
  AND NOT EXISTS (
    SELECT 1
    FROM app.event e
    JOIN app.event_participant ep ON ep.event_id = e.id
    WHERE e.schedule_occurrence_key = o.idempotency_key
      AND NOT ep.dropped
  );

DELETE FROM app.event e
WHERE e.origin = 'system_scheduled'
  AND e.state = 'scheduled'
  AND e.starts_at > clock_timestamp()
  AND NOT EXISTS (
    SELECT 1 FROM app.event_participant ep WHERE ep.event_id = e.id AND NOT ep.dropped
  );

SELECT app.materialize_collection_calendar_horizon(35);

COMMIT;
