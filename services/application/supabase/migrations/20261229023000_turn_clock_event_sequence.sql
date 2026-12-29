-- PL/pgSQL resolved the bad column only after an active game got a checkpoint.
-- Preserve the deployed function's signature, grants and clock policies.
BEGIN;
SET LOCAL lock_timeout = '3s';
DO $fix$
DECLARE
  src text := pg_get_functiondef('app.account_turn_clock_action(uuid,uuid,uuid)'::regprocedure);
  old_order constant text := 'ORDER BY e.event_sequence DESC';
  new_order constant text := 'ORDER BY e.sequence DESC';
BEGIN
  IF position(new_order IN src) > 0 AND position(old_order IN src) = 0 THEN
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_order)) <> 2 THEN
    RAISE EXCEPTION 'Unexpected turn clock event order';
  END IF;
  EXECUTE replace(src, old_order, new_order);
END
$fix$;
COMMIT;
