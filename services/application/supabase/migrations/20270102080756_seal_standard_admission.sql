BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE TRIGGER seal_standard_admission BEFORE UPDATE OR DELETE ON app.release_standard_admission
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

COMMIT;
