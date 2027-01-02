BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE TRIGGER seal_commander_admission BEFORE UPDATE OF release_id,parent,vocabulary OR DELETE
  ON app.dynamic_commander_input FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

COMMIT;
