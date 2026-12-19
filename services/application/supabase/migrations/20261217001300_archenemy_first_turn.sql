-- Keep the committed multiplayer roll transcript, but skip the choice of
-- starting seat. In Archenemy only the archenemy can take the first turn.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.ensure_native_opening_selection(uuid)'::regprocedure);
  needle text := $old$INSERT INTO app.native_opening_selection(game_id, chooser_id, rolls, roll_rounds, choice_expires_at)$old$;
BEGIN
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected opening selection'; END IF;
  EXECUTE replace(src, needle, $new$IF EXISTS (
    SELECT FROM app.room WHERE id = m.room_id AND event_variant = 'archenemy'
  ) THEN
    INSERT INTO app.native_opening_selection(game_id, chooser_id, rolls, roll_rounds, first_id)
    SELECT p_game, chooser, rolls, rounds, id
    FROM app.match_seat WHERE match_id = m.id AND team_ref = 'archenemy'
    RETURNING * INTO STRICT choice;
    RETURN choice;
  END IF;
  $new$ || needle);
END $migration$;
