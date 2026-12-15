BEGIN;

-- The availability question is identical for all unloaned seats in a
-- single locked readiness check. Share only that boolean within this call.
-- Actual deck draws, loan validation and per-seat state remain independent.
DO $readiness$
DECLARE
  src text := pg_get_functiondef('app.lobby_readiness_issue(app.event,uuid,boolean)'::regprocedure);
  marker text := 'ready := app.lobby_bot_ready(ev,seat.id);';
BEGIN
  IF cardinality(string_to_array(src,marker)) <> 2
     OR cardinality(string_to_array(src,'first_issue text;')) <> 2 THEN
    RAISE EXCEPTION 'Unexpected lobby readiness function';
  END IF;
  src := replace(src,'first_issue text;',E'first_issue text;\n  pool_available boolean;');
  EXECUTE replace(src,marker,$check$IF EXISTS (
        SELECT FROM app.event_lent_deck l
        WHERE l.event_id = ev.id AND l.participant_id = seat.id
          AND l.host_account_id = ev.host_account_id
      ) THEN
        ready := app.lobby_bot_ready(ev,seat.id);
      ELSE
        IF pool_available IS NULL THEN
          pool_available := app.lobby_bot_ready(ev,NULL);
        END IF;
        ready := pool_available;
      END IF;$check$);
END $readiness$;

COMMIT;
