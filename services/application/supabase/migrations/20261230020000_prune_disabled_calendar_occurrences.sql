BEGIN;
SET LOCAL lock_timeout = '3s';

-- Remove unstarted or canceled occurrences left behind by schedule slots that
-- were later disabled (`enabled = false`), so disabled legacy slots never
-- clutter the weekly calendar alongside active timezone flights.
DELETE FROM app.collection_scheduled_occurrence o
USING app.collection_event_schedule s
WHERE o.schedule_id = s.id
  AND NOT s.enabled
  AND (o.unified_event_id IS NULL OR o.state = 'canceled');

-- Ensure `app.read_collection_event_calendar` also excludes occurrences from
-- disabled schedule slots unless they actually ran (`open`/`running`/`completed`),
-- while preserving existing grants and security settings.
DO $patch$
DECLARE
  src text := replace(pg_get_functiondef(
    'app.read_collection_event_calendar(timestamp with time zone,timestamp with time zone)'::regprocedure
  ), chr(13), '');
  old_from text := E'  FROM app.collection_scheduled_occurrence o\n  LEFT JOIN app.event e ON e.id = o.unified_event_id\n  LEFT JOIN app.card_set cs ON lower(cs.code) = lower(o.set_code)\n  WHERE o.play_mode = ''collection''';
  old_v1 text := E'  FROM app.collection_scheduled_occurrence o\n  LEFT JOIN app.collection_event_schedule sch ON sch.id = o.schedule_id\n  LEFT JOIN app.event e ON e.id = o.unified_event_id\n  LEFT JOIN app.card_set cs ON lower(cs.code) = lower(o.set_code)\n  WHERE o.play_mode = ''collection''\n    AND (sch.id IS NULL OR sch.enabled OR o.unified_event_id IS NOT NULL)';
  new_from text := E'  FROM app.collection_scheduled_occurrence o\n  LEFT JOIN app.collection_event_schedule sch ON sch.id = o.schedule_id\n  LEFT JOIN app.event e ON e.id = o.unified_event_id\n  LEFT JOIN app.card_set cs ON lower(cs.code) = lower(o.set_code)\n  WHERE o.play_mode = ''collection''\n    AND (sch.id IS NULL OR sch.enabled OR (o.unified_event_id IS NOT NULL AND o.state <> ''canceled''))';
BEGIN
  IF position('o.state <> ''canceled''' IN src) > 0 AND position('LEFT JOIN app.collection_event_schedule sch ON sch.id = o.schedule_id' IN src) > 0 THEN
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_v1)) = 2 THEN
    EXECUTE replace(src, old_v1, new_from);
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_from)) <> 2 THEN
    RAISE EXCEPTION 'Unknown read_collection_event_calendar body';
  END IF;
  EXECUTE replace(src, old_from, new_from);
END
$patch$;

COMMIT;
