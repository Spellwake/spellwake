BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
CREATE TRIGGER owner_generation AFTER INSERT OR UPDATE OR DELETE ON app.custom_card
  FOR EACH ROW EXECUTE FUNCTION app.advance_read_generation('custom');
CREATE TRIGGER reset_generation AFTER TRUNCATE ON app.custom_card
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('custom');
COMMIT;
