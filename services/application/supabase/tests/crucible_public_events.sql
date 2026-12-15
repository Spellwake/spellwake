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

UPDATE app.collection_scheduled_occurrence o
SET state = 'canceled'
FROM (
  SELECT occ.id
  FROM app.collection_scheduled_occurrence occ
  LEFT JOIN app.collection_event_schedule sch ON sch.id = occ.schedule_id
  WHERE (
      occ.format_key = 'crucible'
      OR sch.set_code_mode = 'crucible'
      OR (occ.format_key IN ('draft', 'sealed') AND occ.title ILIKE 'Crucible %')
    )
    AND occ.state IN ('scheduled', 'open')
    AND occ.starts_at > now() - interval '30 minutes'
) target
WHERE o.id = target.id;

INSERT INTO app.collection_scheduled_occurrence
  (idempotency_key, event_kind, title, format_key, set_code, starts_at, state)
VALUES
  ('test-crucible-public-past', 'weekly_swiss', 'Crucible', 'crucible', NULL, now() - interval '1 hour', 'scheduled'),
  ('test-crucible-public-standard', 'weekly_swiss', 'Standard', 'standard', NULL, now() + interval '1 hour', 'scheduled'),
  ('test-crucible-public-standard-draft', 'friday_night_draft', 'Standard Keeper Draft', 'draft', 'FDN', now() + interval '1 hour 30 minutes', 'scheduled'),
  ('test-crucible-public-canceled', 'weekly_swiss', 'Crucible', 'crucible', NULL, now() + interval '2 hours', 'canceled');

SET LOCAL ROLE service_role;
DO $empty$
BEGIN
  IF app.read_upcoming_crucible_events() IS DISTINCT FROM '[]'::jsonb THEN
    RAISE EXCEPTION 'Past, canceled or unrelated events escaped the filter: %', app.read_upcoming_crucible_events();
  END IF;
END $empty$;
RESET ROLE;

-- Insert 8 upcoming Crucible events (Constructed + standalone & multi-set block Limited)
-- out of chronological order to verify inclusion, packMix projection, sorting, and LIMIT 7.
WITH draft_slot AS (
  SELECT id FROM app.collection_event_schedule WHERE slot_key = 'fri-draft-na' LIMIT 1
),
sealed_slot AS (
  SELECT id FROM app.collection_event_schedule WHERE slot_key = 'sat-sealed-challenge' LIMIT 1
)
INSERT INTO app.collection_scheduled_occurrence
  (idempotency_key, schedule_id, event_kind, title, format_key, set_code, spoiler_pack_mix, required_product_kind, starts_at)
VALUES
  ('test-crucible-public-10', NULL, 'weekly_swiss', 'Crucible', 'crucible', NULL, NULL, NULL, now() + interval '10 hours'),
  ('test-crucible-public-4', (SELECT id FROM draft_slot), 'friday_night_draft', 'Crucible Keeper Draft', 'draft', 'ths', NULL, 'draft_booster', now() + interval '4 hours'),
  ('test-crucible-public-3', NULL, 'weekly_swiss', 'Crucible', 'crucible', NULL, NULL, NULL, now() + interval '3 hours'),
  ('test-crucible-public-6', (SELECT id FROM sealed_slot), 'sealed_challenge', 'Crucible Keeper Sealed', 'sealed', 'MOR', ARRAY['MOR','MOR','MOR','LRW','LRW','LRW'], 'draft_booster', now() + interval '6 hours'),
  ('test-crucible-public-5', NULL, 'friday_night_draft', 'Crucible Phantom Draft', 'draft', 'JOU', NULL, NULL, now() + interval '5 hours'),
  ('test-crucible-public-7', NULL, 'weekly_swiss', 'Crucible', 'crucible', NULL, NULL, NULL, now() + interval '7 hours'),
  ('test-crucible-public-8', (SELECT id FROM draft_slot), 'friday_night_draft', 'Crucible Keeper Draft', 'draft', 'BNG', ARRAY['BNG','THS','THS'], 'draft_booster', now() + interval '8 hours'),
  ('test-crucible-public-9', NULL, 'weekly_swiss', 'Crucible', 'crucible', NULL, NULL, NULL, now() + interval '9 hours');

SET LOCAL ROLE service_role;
DO $events$
DECLARE
  actual jsonb := app.read_upcoming_crucible_events();
  expected jsonb;
BEGIN
  expected := jsonb_build_array(
    jsonb_build_object('startsAt', now() + interval '3 hours', 'state', 'scheduled', 'title', 'Crucible', 'formatKey', 'crucible'),
    jsonb_build_object('startsAt', now() + interval '4 hours', 'state', 'scheduled', 'title', 'Crucible Keeper Draft', 'formatKey', 'draft', 'setCode', 'THS'),
    jsonb_build_object('startsAt', now() + interval '5 hours', 'state', 'scheduled', 'title', 'Crucible Phantom Draft', 'formatKey', 'draft', 'setCode', 'JOU', 'packMix', jsonb_build_array('JOU', 'BNG', 'THS')),
    jsonb_build_object('startsAt', now() + interval '6 hours', 'state', 'scheduled', 'title', 'Crucible Keeper Sealed', 'formatKey', 'sealed', 'setCode', 'MOR', 'packMix', jsonb_build_array('MOR', 'MOR', 'MOR', 'LRW', 'LRW', 'LRW')),
    jsonb_build_object('startsAt', now() + interval '7 hours', 'state', 'scheduled', 'title', 'Crucible', 'formatKey', 'crucible'),
    jsonb_build_object('startsAt', now() + interval '8 hours', 'state', 'scheduled', 'title', 'Crucible Keeper Draft', 'formatKey', 'draft', 'setCode', 'BNG', 'packMix', jsonb_build_array('BNG', 'THS', 'THS')),
    jsonb_build_object('startsAt', now() + interval '9 hours', 'state', 'scheduled', 'title', 'Crucible', 'formatKey', 'crucible')
  );
  IF actual IS DISTINCT FROM expected THEN
    RAISE EXCEPTION 'Expected 7 public Crucible events with packMix in chronological order. actual=% expected=%', actual, expected;
  END IF;
END $events$;
ROLLBACK;
