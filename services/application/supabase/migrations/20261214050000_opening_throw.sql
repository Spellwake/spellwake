-- A throw is a presentation cue only. No client supplies a seat, result,
-- starting player or deadline. Rejoining readers can recover missed cues.
CREATE TABLE app.opening_throw (
  game_id uuid NOT NULL REFERENCES app.native_opening_selection(game_id) ON DELETE CASCADE,
  seat_id uuid NOT NULL REFERENCES app.match_seat(id) ON DELETE CASCADE,
  PRIMARY KEY (game_id, seat_id)
);
ALTER TABLE app.opening_throw ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON app.opening_throw FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.opening_throw_status(p_game uuid, p_throw boolean DEFAULT false)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  viewer uuid;
BEGIN
  SELECT s.id INTO viewer
  FROM app.game g
  JOIN app.match m ON m.id = g.match_id
  JOIN app.native_opening_selection o ON o.game_id = g.id
  JOIN app.match_seat s ON s.match_id = m.id
  WHERE g.id = p_game AND coalesce(m.reserved_game_id, m.current_game_id) = g.id
    AND m.state IN ('ready', 'active') AND s.controller_kind = 'human'
    AND s.account_id = app.current_account_id() AND o.first_id IS NULL
    AND jsonb_array_length(o.roll_rounds) > 0;
  IF viewer IS NULL THEN RETURN NULL; END IF;

  IF p_throw THEN
    INSERT INTO app.opening_throw(game_id, seat_id) VALUES (p_game, viewer)
      ON CONFLICT DO NOTHING;
  END IF;
  RETURN jsonb_build_object('viewer', viewer, 'thrown', coalesce((
    SELECT jsonb_agg(t.seat_id ORDER BY t.seat_id)
    FROM app.opening_throw t WHERE t.game_id = p_game
  ), '[]'::jsonb));
END $$;
REVOKE ALL ON FUNCTION app.opening_throw_status(uuid, boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.opening_throw_status(uuid, boolean) TO authenticated;
