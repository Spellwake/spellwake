-- Local database only. Keep the fixtures and schedule changes in this transaction.
BEGIN;
DO $access$
BEGIN
  IF has_function_privilege('anon', 'app.read_upcoming_crucible_events()', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.read_upcoming_crucible_events()', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.read_upcoming_crucible_events()', 'EXECUTE')
  THEN RAISE EXCEPTION 'Unexpected Crucible calendar permissions';
  END IF;
END $access$;

UPDATE app.collection_scheduled_occurrence SET state = 'canceled'
WHERE format_key = 'crucible' AND state IN ('scheduled', 'open')
  AND starts_at > now() - interval '30 minutes';

INSERT INTO app.collection_scheduled_occurrence
  (idempotency_key, event_kind, title, format_key, starts_at, state)
SELECT 'test-crucible-public-' || hours, 'weekly_swiss', 'Test tournament',
       CASE WHEN hours = 1 THEN 'standard' ELSE 'crucible' END,
       now() + hours * interval '1 hour',
       CASE WHEN hours = 2 THEN 'canceled' ELSE 'scheduled' END
FROM unnest(ARRAY[-1,1,2]) AS hours;

SET LOCAL ROLE service_role;
DO $empty$
BEGIN
  IF app.read_upcoming_crucible_events() IS DISTINCT FROM '[]'::jsonb THEN
    RAISE EXCEPTION 'Past, canceled or unrelated events escaped the filter';
  END IF;
END $empty$;
RESET ROLE;

INSERT INTO app.collection_scheduled_occurrence
  (idempotency_key, event_kind, title, format_key, starts_at)
SELECT 'test-crucible-public-' || hours, 'weekly_swiss', 'Test tournament',
       'crucible', now() + hours * interval '1 hour'
FROM unnest(ARRAY[7,4,3,5]) AS hours;

SET LOCAL ROLE service_role;
DO $events$
DECLARE expected jsonb;
BEGIN
  SELECT jsonb_agg(jsonb_build_object(
    'startsAt', now() + hours * interval '1 hour', 'state', 'scheduled'
  ) ORDER BY hours) INTO expected FROM generate_series(3,5) AS hours;
  IF app.read_upcoming_crucible_events() IS DISTINCT FROM expected THEN
    RAISE EXCEPTION 'Expected exactly three public starts in chronological order';
  END IF;
END $events$;
ROLLBACK;
