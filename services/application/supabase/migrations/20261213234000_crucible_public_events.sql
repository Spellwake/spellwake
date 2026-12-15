BEGIN;

-- The public format endpoint reads the same materialized starts as League.
-- It never runs the account calendar's lifecycle sweep or reads participants.
CREATE OR REPLACE FUNCTION app.read_upcoming_crucible_events() RETURNS jsonb
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = '' AS $$
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'startsAt', s.starts_at,
    'state', s.state
  ) ORDER BY s.starts_at, s.id), '[]'::jsonb)
  FROM (
    SELECT o.id, o.starts_at,
      CASE WHEN e.state = 'lobby' THEN 'open' ELSE 'scheduled' END AS state
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.event e ON e.id = o.unified_event_id
    WHERE o.format_key = 'crucible'
      AND o.state IN ('scheduled', 'open')
      AND o.starts_at > now() - interval '30 minutes'
      AND (
        (o.unified_event_id IS NULL AND o.state = 'scheduled' AND o.starts_at > now())
        OR (e.origin = 'system_scheduled' AND e.visibility = 'open'
            AND e.state = 'lobby' AND coalesce(e.lobby_expires_at, o.starts_at + interval '30 minutes') > now())
      )
    ORDER BY o.starts_at, o.id
    LIMIT 3
  ) s;
$$;

-- Only the server calls this fixed, read-only projection. Keep direct table
-- privileges and the authenticated player calendar unchanged.
REVOKE ALL ON FUNCTION app.read_upcoming_crucible_events() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_upcoming_crucible_events() TO service_role;
NOTIFY pgrst, 'reload schema';
COMMIT;
