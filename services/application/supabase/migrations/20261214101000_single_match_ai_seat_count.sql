-- Pass the authoritative roster size on both preparation and retry. A host
-- spectating two AI seats cannot use the one-human, one-AI table profile.
DO $roster$
DECLARE
  src text := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker text := $old$'playMode',ev.play_mode,'hasAi',EXISTS ($old$;
BEGIN
  IF array_length(string_to_array(src, marker), 1) <> 3 THEN
    RAISE EXCEPTION 'Unexpected single match start response';
  END IF;
  EXECUTE replace(src, marker, $new$'aiSeatCount',(
        SELECT count(*) FROM app.event_participant
        WHERE event_id=ev.id AND NOT dropped AND controller_kind='ai'
      ),
      'playMode',ev.play_mode,'hasAi',EXISTS ($new$);
END
$roster$;
