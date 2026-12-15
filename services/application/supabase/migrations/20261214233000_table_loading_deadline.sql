BEGIN;

-- Only game zero has a table to assemble. Existing games and later games
-- in a series keep their original opening and sideboard deadlines.
CREATE TABLE app.opening_wait (
  game_id uuid PRIMARY KEY REFERENCES app.game(id) ON DELETE CASCADE,
  deadline_at timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '2 minutes'),
  released_at timestamptz,
  canceled_at timestamptz,
  CHECK (released_at IS NULL OR (released_at < deadline_at AND canceled_at IS NULL)),
  CHECK (canceled_at IS NULL OR canceled_at >= deadline_at)
);
ALTER TABLE app.opening_wait ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.opening_wait FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.opening_wait FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE INDEX opening_wait_due ON app.opening_wait(deadline_at, game_id)
  WHERE released_at IS NULL AND canceled_at IS NULL;

-- Clients must be able to report before a roll or a chooser exists.
ALTER TABLE app.opening_load ADD COLUMN ready_until timestamptz,
  DROP CONSTRAINT opening_load_game_id_fkey,
  ADD FOREIGN KEY (game_id) REFERENCES app.game(id) ON DELETE CASCADE;

CREATE FUNCTION app.begin_table_load() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF EXISTS (
    SELECT FROM app.match_seat WHERE match_id = NEW.match_id AND controller_kind = 'human'
  ) THEN
    INSERT INTO app.opening_wait(game_id) VALUES (NEW.id);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.begin_table_load() FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER begin_table_load AFTER INSERT ON app.game
  FOR EACH ROW WHEN (NEW.game_index = 0 AND NEW.state = 'reserved')
  EXECUTE FUNCTION app.begin_table_load();

-- Reuse the reserved-game no-contest transaction. It retains the original
-- room receipt, cancels the unopened game, stops bots and queues settlement.
-- Lock the same parents in the same order as the terminal writer.
CREATE FUNCTION app.expire_table_load(p_game uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  parent uuid;
  v_room uuid;
  m app.match;
  source text := 'opening-load-timeout:' || p_game::text;
  incident jsonb;
  outcome jsonb;
BEGIN
  SELECT g.match_id, candidate.room_id INTO parent, v_room
  FROM app.opening_wait w
  JOIN app.game g ON g.id = w.game_id
  JOIN app.match candidate ON candidate.id = g.match_id
  WHERE w.game_id = p_game AND w.deadline_at <= clock_timestamp()
    AND w.released_at IS NULL AND w.canceled_at IS NULL
    AND g.state = 'reserved' AND g.game_index = 0
    AND candidate.reserved_game_id = g.id AND candidate.state = 'ready'
    AND candidate.availability = 'available';
  IF NOT FOUND THEN RETURN; END IF;

  PERFORM id FROM app.account WHERE id IN (
    SELECT account_id FROM app.match_seat WHERE match_id = parent
    UNION SELECT sponsor_id FROM app.match_seat WHERE match_id = parent
  ) ORDER BY id FOR NO KEY UPDATE;
  PERFORM id FROM app.room WHERE id = v_room FOR NO KEY UPDATE;
  PERFORM b.id FROM app.ai_runner_binding b JOIN app.room_slot slot ON slot.id = b.room_slot_id
  WHERE slot.room_id = v_room OR b.match_seat_id IN (SELECT id FROM app.match_seat WHERE match_id = parent)
  ORDER BY b.id FOR NO KEY UPDATE OF b;
  SELECT * INTO m FROM app.match WHERE id = parent AND state = 'ready'
    AND availability = 'available' AND reserved_game_id = p_game FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN; END IF;

  UPDATE app.opening_wait SET canceled_at = clock_timestamp()
  WHERE game_id = p_game AND deadline_at <= clock_timestamp()
    AND released_at IS NULL AND canceled_at IS NULL;
  IF NOT FOUND THEN RETURN; END IF;

  incident := app.pause_match_between_games(m.id, m.revision, m.availability_revision,
    clock_timestamp(), 'server_process', source, p_game);
  IF incident->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='opening timeout lost its reservation';
  END IF;
  outcome := app.finalize_unrecoverable_match(m.id, m.revision + 1, m.availability_revision + 1,
    (incident#>>'{data,incidentId}')::uuid, source);
  IF outcome->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='opening timeout failed to settle';
  END IF;
END $$;
REVOKE ALL ON FUNCTION app.expire_table_load(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.opening_load_status(p_game uuid, p_progress integer)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  viewer uuid;
  parent uuid;
  waiting app.opening_wait;
  observed timestamptz;
BEGIN
  IF p_progress IS NULL OR p_progress NOT BETWEEN 0 AND 100 THEN RETURN NULL; END IF;
  SELECT s.id, s.match_id INTO viewer, parent FROM app.game g
  JOIN app.match_seat s ON s.match_id = g.match_id
  WHERE g.id = p_game AND s.controller_kind = 'human' AND s.account_id = app.current_account_id();
  IF NOT FOUND THEN RETURN NULL; END IF;

  SELECT * INTO waiting FROM app.opening_wait WHERE game_id = p_game;
  IF waiting.deadline_at <= clock_timestamp() AND waiting.released_at IS NULL THEN
    IF waiting.canceled_at IS NULL THEN PERFORM app.expire_table_load(p_game); END IF;
    IF EXISTS (SELECT FROM app.opening_wait WHERE game_id = p_game AND canceled_at IS NOT NULL) THEN
      RETURN jsonb_build_object('viewer', viewer, 'progress', '{}'::jsonb, 'canceled', true);
    END IF;
  END IF;

  -- Serializing final reports on this match makes concurrent last arrivals
  -- observe one another and gives the deadline and release a single winner.
  PERFORM FROM app.match WHERE id = parent AND reserved_game_id = p_game
    AND state = 'ready' AND availability = 'available' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN NULL; END IF;
  SELECT * INTO waiting FROM app.opening_wait WHERE game_id = p_game;
  IF NOT FOUND AND NOT EXISTS (
    SELECT FROM app.native_opening_selection WHERE game_id = p_game
      AND first_id IS NULL AND jsonb_array_length(roll_rounds) > 0
  ) THEN RETURN NULL; END IF;
  IF EXISTS (SELECT FROM app.native_opening_selection WHERE game_id = p_game AND first_id IS NOT NULL)
    THEN RETURN NULL; END IF;
  observed := clock_timestamp();
  IF waiting.released_at IS NULL AND observed >= waiting.deadline_at THEN RETURN NULL; END IF;

  -- Ready clients keep reporting while they wait. Drop stale confirmations
  -- before counting seats, so a player who left cannot start a later arrival's
  -- clock. Renew at most once every five seconds to bound writes.
  IF waiting.game_id IS NOT NULL AND waiting.released_at IS NULL THEN
    DELETE FROM app.opening_load WHERE game_id = p_game AND ready_until <= observed;
  END IF;
  INSERT INTO app.opening_load AS l(game_id, seat_id, progress, ready_until)
  SELECT p_game, viewer, p_progress, CASE WHEN p_progress = 100 THEN observed + interval '20 seconds' END
  WHERE NOT EXISTS (
    SELECT FROM app.opening_load WHERE game_id = p_game AND seat_id = viewer AND progress >= p_progress
      AND (p_progress < 100 OR ready_until > observed + interval '15 seconds')
  )
  ON CONFLICT (game_id, seat_id) DO UPDATE SET progress = excluded.progress, ready_until = excluded.ready_until;

  IF p_progress = 100 AND waiting.game_id IS NOT NULL AND waiting.released_at IS NULL AND NOT EXISTS (
    SELECT FROM app.match_seat s WHERE s.match_id = parent AND s.controller_kind = 'human'
    AND NOT EXISTS (
      SELECT FROM app.opening_load l WHERE l.game_id = p_game AND l.seat_id = s.id AND l.progress = 100
    )
  ) THEN
    UPDATE app.opening_wait SET released_at = observed WHERE game_id = p_game;
    PERFORM app.ensure_native_opening_selection(p_game);
  END IF;
  RETURN jsonb_build_object('viewer', viewer, 'progress', (
    SELECT jsonb_object_agg(l.seat_id, l.progress)
    FROM app.opening_load l WHERE l.game_id = p_game
  ));
END $$;

CREATE FUNCTION app.sweep_table_loads(p_limit integer) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  expired uuid;
BEGIN
  FOR expired IN
    SELECT w.game_id FROM app.opening_wait w JOIN app.game g ON g.id = w.game_id
    JOIN app.match m ON m.id = g.match_id AND m.reserved_game_id = g.id
    WHERE w.deadline_at <= statement_timestamp() AND w.released_at IS NULL
      AND w.canceled_at IS NULL AND m.state = 'ready' AND m.availability = 'available'
    ORDER BY w.deadline_at, w.game_id LIMIT p_limit
  LOOP
    PERFORM app.expire_table_load(expired);
  END LOOP;
END $$;
REVOKE ALL ON FUNCTION app.sweep_table_loads(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Keep existing security-definer owners, grants and unrelated lifecycle
-- checks intact. Each substitution must match exactly once on upgrade.
DO $migration$
DECLARE
  patch record;
  original text;
BEGIN
  FOR patch IN SELECT * FROM (VALUES
    -- Withhold even the committed rolls and the choice deadline. All
    -- selectors (including bots and timeout workers) pass through here.
    ('app.ensure_native_opening_selection(uuid)',
     $old$  SELECT * INTO choice FROM app.native_opening_selection WHERE game_id = p_game;$old$,
     $new$  IF EXISTS (SELECT FROM app.opening_wait WHERE game_id = p_game AND released_at IS NULL) THEN
    RETURN NULL;
  END IF;
  SELECT * INTO choice FROM app.native_opening_selection WHERE game_id = p_game;$new$),
    -- Fence direct host acceptance too, before it can create a game clock.
    ('app.accept_reserved_game(uuid,numeric,uuid,text,jsonb)',
     $old$OR g.match_id <> m.id OR g.state <> 'reserved'$old$,
     $new$OR EXISTS (SELECT FROM app.opening_wait WHERE game_id = g.id AND released_at IS NULL)
    OR g.match_id <> m.id OR g.state <> 'reserved'$new$),

    -- An unopened timeout has no rated game. Do not require an active season,
    -- consume a format sequence, or create competitive credit for either player.
    ('app.finalize_unrecoverable_match(uuid,numeric,numeric,uuid,text)',
     $old$ IF m.competitive THEN$old$,
     $new$ IF m.competitive AND NOT EXISTS (
    SELECT FROM app.opening_wait w WHERE w.game_id = m.reserved_game_id
      AND w.canceled_at IS NOT NULL AND cardinality(final_games) = 0
 ) THEN$new$),
    ('app.finalize_unrecoverable_match(uuid,numeric,numeric,uuid,text)',
     $old$CASE WHEN m.competitive THEN m.format_id END,sequence_value$old$,
     $new$CASE WHEN sequence_value IS NOT NULL THEN m.format_id END,sequence_value$new$),
    ('app.check_match_progression(uuid[])',
     $old$((m.competitive AND (m.mode<>'collection' OR r.ranking_format_id IS DISTINCT FROM m.format_id OR r.rank_sequence IS NULL))$old$,
     $new$((m.competitive AND CASE WHEN r.outcome = 'no_contest' AND cardinality(r.final_game_ids) = 0 AND EXISTS (
       SELECT FROM app.game g JOIN app.opening_wait w ON w.game_id = g.id
       WHERE g.match_id = m.id AND g.game_index = 0 AND w.canceled_at IS NOT NULL
     ) THEN r.ranking_format_id IS NOT NULL OR r.rank_sequence IS NOT NULL
     ELSE m.mode<>'collection' OR r.ranking_format_id IS DISTINCT FROM m.format_id OR r.rank_sequence IS NULL END)$new$),

    -- Both existing worker paths sweep expired tables, even if every browser
    -- has gone away. Pending loads cannot occupy the selector work queue.
    ('app.read_pending_native_openings(integer)',
     $old$  FOR rec IN$old$,
     $new$  PERFORM app.sweep_table_loads(v_lim);
  FOR rec IN$new$),
    ('app.read_pending_native_openings(integer)',
     $old$      AND m.reserved_game_id = g.id$old$,
     $new$      AND m.reserved_game_id = g.id
      AND NOT EXISTS (SELECT FROM app.opening_wait w WHERE w.game_id = g.id AND w.released_at IS NULL)$new$),
    ('app.dispatch_native_opening_choices(integer)',
     $old$ FOR game_id IN$old$,
     $new$ PERFORM app.sweep_table_loads(p_limit);
 FOR game_id IN$new$),
    ('app.dispatch_native_opening_choices(integer)',
     $old$  WHERE m.state='ready' AND m.availability='available' AND g.state='reserved'$old$,
     $new$  WHERE m.state='ready' AND m.availability='available' AND g.state='reserved'
   AND NOT EXISTS (SELECT FROM app.opening_wait w WHERE w.game_id = g.id AND w.released_at IS NULL)$new$),

    -- Send the authenticated seating plan while the selector is withheld.
    ('app.read_my_active_session()',
     $old$    JOIN app.native_opening_selection o ON o.game_id = coalesce(m.reserved_game_id, m.current_game_id)$old$,
     $new$    LEFT JOIN app.native_opening_selection o ON o.game_id = coalesce(m.reserved_game_id, m.current_game_id)
    LEFT JOIN app.opening_wait w ON w.game_id = m.reserved_game_id AND w.released_at IS NULL$new$),
    ('app.read_my_active_session()',
     $old$'gameId', o.game_id, 'chooserSeatId', o.chooser_id$old$,
     $new$'gameId', coalesce(w.game_id, o.game_id), 'chooserSeatId', o.chooser_id$new$),
    ('app.read_my_active_session()',
     $old$AND (jsonb_array_length(o.roll_rounds) > 0 OR ($old$,
     $new$AND (w.game_id IS NOT NULL OR jsonb_array_length(o.roll_rounds) > 0 OR ($new$),
    ('app.read_my_active_session()',
     $old$    IF v_opening->'rollRounds' = '[]'::jsonb THEN$old$,
     $new$    IF v_opening->'chooserSeatId' = 'null'::jsonb THEN
      v_opening := v_opening || jsonb_build_object('preparing', true, 'yourChoice', false, 'rollRounds', '[]'::jsonb);
    ELSIF v_opening->'rollRounds' = '[]'::jsonb THEN$new$),
    ('app.read_my_active_session()',
     $old$    JOIN app.native_opening_selection o ON o.game_id = m.reserved_game_id$old$,
     $new$    LEFT JOIN app.native_opening_selection o ON o.game_id = m.reserved_game_id
    LEFT JOIN app.opening_wait w ON w.game_id = m.reserved_game_id AND w.released_at IS NULL$new$),
    ('app.read_my_active_session()',
     $old$AND o.first_id IS NULL AND o.choice_expires_at > now()$old$,
     $new$AND (w.game_id IS NOT NULL OR (o.first_id IS NULL AND o.choice_expires_at > now()))$new$),
    -- Preserve the canceled game identity for a late ranked-room reconnect.
    ('app.read_room_game(uuid)',
     $old$g.id = coalesce(m.reserved_game_id, m.current_game_id)$old$,
     $new$g.id = coalesce(m.reserved_game_id, m.current_game_id, (
    SELECT initial.id FROM app.game initial JOIN app.opening_wait w ON w.game_id = initial.id
    WHERE initial.match_id = m.id AND initial.game_index = 0 AND w.canceled_at IS NOT NULL
  ))$new$)
  ) AS edits(signature, needle, replacement)
  LOOP
    original := replace(pg_get_functiondef(patch.signature::regprocedure), chr(13), '');
    IF array_length(string_to_array(original, patch.needle), 1) IS DISTINCT FROM 2 THEN
      RAISE EXCEPTION 'Unexpected opening lifecycle definition for %', patch.signature;
    END IF;
    EXECUTE replace(original, patch.needle, patch.replacement);
  END LOOP;
END $migration$;

COMMIT;
