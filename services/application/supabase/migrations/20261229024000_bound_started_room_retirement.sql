-- A hashed subplan for a started room used to run expensive terminal proofs
-- on every match. Materialize the room's lookup before calling the proof.
-- Keep the same NOT EXISTS rule, including when the room has no match.
BEGIN;
SET LOCAL lock_timeout = '3s';
DO $fix$
DECLARE
  src text := pg_get_functiondef('app.account_game_retirement_blocked(uuid)'::regprocedure);
  old_check constant text := $old$NOT EXISTS(SELECT 1 FROM app.match m WHERE m.room_id=r.id AND app.retirement_match_ready(m.id))$old$;
  new_check constant text := $new$NOT EXISTS(
   WITH room_matches AS MATERIALIZED (
     SELECT m.id FROM app.match m WHERE m.room_id = r.id
   )
   SELECT 1 FROM room_matches m WHERE app.retirement_match_ready(m.id)
 )$new$;
BEGIN
  IF position(new_check IN src) > 0 AND position(old_check IN src) = 0 THEN
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_check)) <> 2 THEN
    RAISE EXCEPTION 'Unexpected started-room retirement proof';
  END IF;
  EXECUTE replace(src, old_check, new_check);
END
$fix$;
COMMIT;
