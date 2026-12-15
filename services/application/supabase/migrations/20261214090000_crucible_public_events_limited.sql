BEGIN;
-- Include Crucible Limited slots (`draft` / `sealed` driven by `set_code_mode = 'crucible'`
-- or Crucible Limited wildcards) alongside Crucible Constructed in the public calendar,
-- and expose event title, format key, and featured set code across the next full week (7 events).
CREATE OR REPLACE FUNCTION app.read_upcoming_crucible_events() RETURNS jsonb
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = '' AS $$
  SELECT coalesce(jsonb_agg(
    jsonb_strip_nulls(jsonb_build_object(
      'startsAt', s.starts_at,
      'state', s.state,
      'title', s.title,
      'formatKey', s.format_key,
      'setCode', s.set_code
    ))
    ORDER BY s.starts_at, s.id
  ), '[]'::jsonb)
  FROM (
    SELECT
      o.id,
      o.starts_at,
      CASE WHEN e.state = 'lobby' THEN 'open' ELSE 'scheduled' END AS state,
      o.title,
      o.format_key,
      nullif(upper(btrim(coalesce(o.set_code, ''))), '') AS set_code
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.collection_event_schedule sch ON sch.id = o.schedule_id
    LEFT JOIN app.event e ON e.id = o.unified_event_id
    WHERE (
        o.format_key = 'crucible'
        OR sch.set_code_mode = 'crucible'
        OR (o.format_key IN ('draft', 'sealed') AND o.title ILIKE 'Crucible %')
      )
      AND o.state IN ('scheduled', 'open')
      AND o.starts_at > now() - interval '30 minutes'
      AND (
        (o.unified_event_id IS NULL AND o.state = 'scheduled' AND o.starts_at > now())
        OR (e.origin = 'system_scheduled' AND e.visibility = 'open'
            AND e.state = 'lobby' AND coalesce(e.lobby_expires_at, o.starts_at + interval '30 minutes') > now())
      )
    ORDER BY o.starts_at, o.id
    LIMIT 7
  ) s;
$$;
REVOKE ALL ON FUNCTION app.read_upcoming_crucible_events() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_upcoming_crucible_events() TO service_role;
NOTIFY pgrst, 'reload schema';
COMMIT;
