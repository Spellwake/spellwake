-- Replaying the same host input cannot bring an old revision back. Report
-- that conflict once instead of inviting PostgREST to retry SQLSTATE 40001.
-- Keep the exception so both the parent and candidate claims roll back.
BEGIN;
SET LOCAL lock_timeout = '3s';
DO $fix$
DECLARE
  src text := pg_get_functiondef('app.commit_native_host_input(uuid,uuid,jsonb,jsonb)'::regprocedure);
  old_error constant text := $old$ERRCODE='40001',MESSAGE='native system basis changed'$old$;
  new_error constant text := $new$ERRCODE='PT409',MESSAGE='native system basis changed'$new$;
BEGIN
  IF position(new_error IN src) > 0 AND position(old_error IN src) = 0 THEN
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_error)) <> 2 THEN
    RAISE EXCEPTION 'Unexpected native host input conflict check';
  END IF;
  EXECUTE replace(src, old_error, new_error);
END
$fix$;
COMMIT;
