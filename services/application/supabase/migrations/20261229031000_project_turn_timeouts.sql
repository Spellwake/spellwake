-- Clock concessions and manual concessions share the same retained game result.
-- Only refine the participant-facing reason when the terminal event links to an
-- accepted clock command. Leave the original result and replay evidence intact.
BEGIN;
SET LOCAL lock_timeout = '3s';
DO $fix$
DECLARE
  src text := pg_get_functiondef('app.read_match_games(uuid,uuid,integer)'::regprocedure);
  old_reason constant text := $old$'endReason',r.end_reason$old$;
  new_reason constant text := $new$'endReason',CASE
        WHEN r.end_reason = 'native_concession' AND EXISTS (
          SELECT 1
          FROM app.game_event e
          JOIN app.command_receipt child ON child.id = e.source_receipt_id
          JOIN app.command_receipt parent ON parent.id = CASE
            WHEN child.request_ref ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
              THEN child.request_ref::uuid
          END
          WHERE e.id = r.source_event_id AND e.game_id = g.id
            AND child.scope = 'host_candidate_v1' AND child.state = 'accepted'
            AND parent.scope = 'native_host_input_v1' AND parent.state = 'accepted'
            AND parent.target_ref = g.id::text
            AND parent.normalized_source->>'childReceiptId' = child.id::text
            AND parent.normalized_source->'original'->>'kind' = 'clock'
        ) THEN 'native_turn_timeout'
        ELSE r.end_reason
      END$new$;
BEGIN
  IF position(new_reason IN src) > 0 AND position(old_reason IN src) = 0 THEN
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_reason)) <> 2 THEN
    RAISE EXCEPTION 'Unexpected match history reason projection';
  END IF;
  EXECUTE replace(src, old_reason, new_reason);
END
$fix$;
COMMIT;
