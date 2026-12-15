-- A series only rolls for game one. Subsequent games already have a chooser
-- from the preceding result. Publish that reservation through the same
-- participant-only session projection, without manufacturing a dice roll.
DO $migration$
DECLARE
  original text := replace(pg_get_functiondef('app.read_my_active_session()'::regprocedure), chr(13), '');
  needle text := 'AND jsonb_array_length(o.roll_rounds) > 0;';
  replacement text := $body$AND (jsonb_array_length(o.roll_rounds) > 0 OR (
        m.structure = 'bo3' AND o.roll_rounds = '[]'::jsonb AND EXISTS (
          SELECT 1 FROM app.game g
          WHERE g.id = o.game_id AND g.match_id = m.id AND g.game_index > 0
        )
      ));
    IF v_opening->'rollRounds' = '[]'::jsonb THEN
      v_opening := v_opening || jsonb_build_object('fromPreviousGame', true);
    END IF;$body$;
BEGIN
  IF array_length(string_to_array(original, needle), 1) IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'Unexpected active session opening projection';
  END IF;
  EXECUTE replace(original, needle, replacement);
END $migration$;
