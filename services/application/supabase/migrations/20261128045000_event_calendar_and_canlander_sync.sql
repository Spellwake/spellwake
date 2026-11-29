-- Automated Canadian Highlander points sync audit trail and Collection Play
-- scheduled event calendar (Open Play remains an unscheduled free-for-all sandbox).
BEGIN;

-- 1. Immutable Canadian Highlander automated points-list sync runs.
CREATE TABLE app.canlander_points_sync_run (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  source_url text NOT NULL CHECK (length(btrim(source_url)) BETWEEN 1 AND 1024),
  content_digest text NOT NULL CHECK (content_digest ~ '^sha256:[0-9a-f]{64}$'),
  entry_count integer NOT NULL CHECK (entry_count >= 0),
  status text NOT NULL CHECK (status IN ('unchanged', 'published', 'rejected')),
  legality_revision_id uuid REFERENCES app.legality_revision(id) ON DELETE RESTRICT,
  checked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (
    (status = 'rejected' AND legality_revision_id IS NULL)
    OR (status IN ('unchanged', 'published') AND entry_count >= 20)
  )
);

CREATE INDEX canlander_points_sync_run_checked_idx
  ON app.canlander_points_sync_run (checked_at DESC);

ALTER TABLE app.canlander_points_sync_run ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.canlander_points_sync_run FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.canlander_points_sync_run FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, source_url, content_digest, entry_count, status, legality_revision_id, checked_at)
  ON app.canlander_points_sync_run TO authenticated;
GRANT SELECT ON app.canlander_points_sync_run TO service_role;

CREATE POLICY authenticated_canlander_sync_read ON app.canlander_points_sync_run
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TRIGGER canlander_points_sync_run_history
  BEFORE UPDATE OR DELETE ON app.canlander_points_sync_run
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- 2. Automated Collection Play recurring event calendar rules.
CREATE TABLE app.collection_event_schedule (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  slot_key text NOT NULL UNIQUE CHECK (slot_key ~ '^[a-z0-9][a-z0-9-]{2,63}$'),
  weekday smallint NOT NULL CHECK (weekday BETWEEN 0 AND 6),
  utc_hour smallint NOT NULL CHECK (utc_hour BETWEEN 0 AND 23),
  event_kind text NOT NULL CHECK (event_kind IN (
    'weekly_swiss',
    'spotlight_flashback_draft',
    'friday_night_draft',
    'weekend_major_swiss',
    'commander_bracket_showcase',
    'sealed_challenge'
  )),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 160),
  format_key text NOT NULL CHECK (length(btrim(format_key)) BETWEEN 1 AND 64),
  entry_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (entry_coins >= 0 AND scale(entry_coins) = 0),
  burn_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (burn_coins >= 0 AND burn_coins <= entry_coins AND scale(burn_coins) = 0),
  required_product_kind text,
  required_product_qty integer NOT NULL DEFAULT 0 CHECK (required_product_qty >= 0),
  min_players integer NOT NULL CHECK (min_players >= 2),
  max_players integer NOT NULL CHECK (max_players >= min_players),
  trophy_title text NOT NULL CHECK (length(btrim(trophy_title)) BETWEEN 1 AND 160),
  enabled boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.collection_event_schedule ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.collection_event_schedule FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.collection_event_schedule FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, slot_key, weekday, utc_hour, event_kind, title, format_key, entry_coins, burn_coins, required_product_kind, required_product_qty, min_players, max_players, trophy_title, enabled)
  ON app.collection_event_schedule TO authenticated;
GRANT SELECT ON app.collection_event_schedule TO service_role;

CREATE POLICY authenticated_collection_schedule_read ON app.collection_event_schedule
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, event_kind, title, format_key,
  entry_coins, burn_coins, required_product_kind, required_product_qty,
  min_players, max_players, trophy_title
) VALUES
  ('mon-pauper-swiss', 0, 23, 'weekly_swiss', 'Monday Pauper Weekly Swiss', 'pauper', 500, 75, NULL, 0, 8, 64, 'Monday Pauper Champion'),
  ('tue-standard-swiss', 1, 23, 'weekly_swiss', 'Tuesday Standard Weekly Swiss', 'standard', 500, 75, NULL, 0, 8, 64, 'Tuesday Standard Champion'),
  ('wed-flashback-draft', 2, 23, 'spotlight_flashback_draft', 'Wednesday Spotlight Flashback Draft', 'draft', 600, 200, 'draft_booster', 3, 8, 8, 'Flashback Draft 3-0 Trophy'),
  ('thu-modern-swiss', 3, 23, 'weekly_swiss', 'Thursday Modern Weekly Swiss', 'modern', 500, 75, NULL, 0, 8, 64, 'Thursday Modern Champion'),
  ('fri-fnm-draft', 4, 23, 'friday_night_draft', 'Friday Night Keeper Draft', 'draft', 600, 200, 'play_booster', 3, 8, 8, 'FNM Draft 3-0 Trophy'),
  ('sat-weekend-major', 5, 18, 'weekend_major_swiss', 'Saturday Weekend Major Swiss', 'legacy', 500, 75, NULL, 0, 8, 128, 'Weekend Major Champion'),
  ('sun-sealed-challenge', 6, 18, 'sealed_challenge', 'Sunday Keeper Sealed Challenge', 'sealed', 600, 200, 'play_booster', 6, 8, 64, 'Sunday Sealed Champion')
ON CONFLICT (slot_key) DO NOTHING;

-- 3. Materialized idempotent Collection Play scheduled event occurrences.
CREATE TABLE app.collection_scheduled_occurrence (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  idempotency_key text NOT NULL UNIQUE CHECK (length(btrim(idempotency_key)) BETWEEN 1 AND 160),
  schedule_id uuid REFERENCES app.collection_event_schedule(id) ON DELETE RESTRICT,
  event_kind text NOT NULL CHECK (event_kind IN (
    'weekly_swiss',
    'spotlight_flashback_draft',
    'friday_night_draft',
    'weekend_major_swiss',
    'commander_bracket_showcase',
    'sealed_challenge',
    'quarterly_prerelease_sealed',
    'quarterly_prerelease_two_headed_giant'
  )),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 160),
  format_key text NOT NULL CHECK (length(btrim(format_key)) BETWEEN 1 AND 64),
  set_code text,
  starts_at timestamptz NOT NULL,
  limited_event_id uuid UNIQUE REFERENCES app.limited_event(id) ON DELETE RESTRICT,
  swiss_tournament_id uuid UNIQUE REFERENCES app.swiss_tournament(id) ON DELETE RESTRICT,
  state text NOT NULL DEFAULT 'scheduled' CHECK (state IN ('scheduled', 'open', 'running', 'completed', 'canceled')),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (NOT (limited_event_id IS NOT NULL AND swiss_tournament_id IS NOT NULL))
);

CREATE INDEX collection_scheduled_occurrence_starts_idx
  ON app.collection_scheduled_occurrence (starts_at);

ALTER TABLE app.collection_scheduled_occurrence ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.collection_scheduled_occurrence FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.collection_scheduled_occurrence FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at, limited_event_id, swiss_tournament_id, state)
  ON app.collection_scheduled_occurrence TO authenticated;
GRANT SELECT ON app.collection_scheduled_occurrence TO service_role;

CREATE POLICY authenticated_collection_occurrence_read ON app.collection_scheduled_occurrence
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- 4. Authenticated RPC to read upcoming Collection Play scheduled occurrences.
CREATE FUNCTION app.read_collection_event_calendar(p_from timestamptz, p_until timestamptz) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  window_from timestamptz := coalesce(p_from, clock_timestamp());
  window_until timestamptz := coalesce(p_until, window_from + interval '14 days');
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF window_until < window_from OR window_until - window_from > interval '60 days' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('window', 'calendar window must be between 0 and 60 days'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', o.id,
    'idempotencyKey', o.idempotency_key,
    'eventKind', o.event_kind,
    'title', o.title,
    'formatKey', o.format_key,
    'setCode', o.set_code,
    'startsAt', to_char(o.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
    'limitedEventId', o.limited_event_id,
    'swissTournamentId', o.swiss_tournament_id,
    'state', o.state
  ) ORDER BY o.starts_at ASC, o.idempotency_key ASC), '[]'::jsonb)
  INTO items
  FROM app.collection_scheduled_occurrence o
  WHERE o.starts_at >= window_from
    AND o.starts_at <= window_until
    AND o.state <> 'canceled';

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END $$;

REVOKE ALL ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz) TO authenticated;

COMMIT;
