BEGIN;

-- A seat can report its own room loading progress during an opening.
-- These display cues never authorize a move or change a game deadline.
CREATE TABLE app.opening_load (
  game_id uuid NOT NULL REFERENCES app.native_opening_selection(game_id) ON DELETE CASCADE,
  seat_id uuid NOT NULL REFERENCES app.match_seat(id) ON DELETE CASCADE,
  progress smallint NOT NULL CHECK (progress BETWEEN 0 AND 100),
  PRIMARY KEY (game_id, seat_id)
);
ALTER TABLE app.opening_load ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.opening_load FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.opening_load FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.opening_load_status(p_game uuid, p_progress integer)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  viewer uuid;
BEGIN
  IF p_progress IS NULL OR p_progress NOT BETWEEN 0 AND 100 THEN RETURN NULL; END IF;

  SELECT s.id INTO viewer
  FROM app.game g
  JOIN app.match m ON m.id = g.match_id
  JOIN app.native_opening_selection o ON o.game_id = g.id
  JOIN app.match_seat s ON s.match_id = m.id
  WHERE g.id = p_game AND m.reserved_game_id = g.id AND m.state = 'ready'
    AND s.controller_kind = 'human' AND s.account_id = app.current_account_id()
    AND o.first_id IS NULL AND jsonb_array_length(o.roll_rounds) > 0;
  IF viewer IS NULL THEN RETURN NULL; END IF;

  INSERT INTO app.opening_load AS l(game_id, seat_id, progress)
  VALUES (p_game, viewer, p_progress)
  ON CONFLICT (game_id, seat_id) DO UPDATE SET progress = excluded.progress
  WHERE l.progress < excluded.progress;

  RETURN jsonb_build_object('viewer', viewer, 'progress', (
    SELECT jsonb_object_agg(l.seat_id, l.progress)
    FROM app.opening_load l WHERE l.game_id = p_game
  ));
END $$;
REVOKE ALL ON FUNCTION app.opening_load_status(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.opening_load_status(uuid, integer) TO authenticated;

COMMIT;
