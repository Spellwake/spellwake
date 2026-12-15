BEGIN;

-- Match results can have multiple winning seats. Process the original
-- activity exactly once, using the existing per-game milestone cursor.
DO $milestones$
DECLARE
  src text := pg_get_functiondef('app.consume_milestone_game_activity(uuid,integer)'::regprocedure);
  old_check text := 'outcome.winner_seat_id IS NOT NULL AND outcome.winner_seat_id = seat_row.seat_id';
BEGIN
  IF position(old_check IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown milestone winner check';
  END IF;
  EXECUTE replace(src, old_check, 'seat_row.seat_id = ANY(outcome.winner_seat_ids)');
END $milestones$;

-- A game can finish before its result handoff, or between games of a series.
-- The native participant reader requires BOTH game and match to be terminal
-- for completed disclosure. Preserve the ordinary, seat-filtered view while
-- the match remains live. Never release a completed replay early.
DO $disclosure$
DECLARE
  src text := pg_get_functiondef('app.native_disclosure_source(uuid,uuid)'::regprocedure);
  marker text := $marker$RETURN jsonb_build_object('live',true,'completed',full_terminal,$marker$;
BEGIN
  IF position(marker IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown native disclosure contract';
  END IF;
  EXECUTE replace(src, marker, $guard$
 IF full_terminal AND NOT EXISTS (
   SELECT FROM app.match WHERE id=game_row.match_id AND state IN ('completed','no_contest')
 ) THEN
   RETURN jsonb_build_object('live',true,'completed',false,'operationalPrefix',false,'replayManifestId',NULL);
 END IF;
 $guard$ || marker);
END $disclosure$;

COMMIT;
