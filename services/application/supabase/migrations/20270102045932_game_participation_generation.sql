BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
CREATE TRIGGER owner_generation AFTER INSERT OR UPDATE OR DELETE ON app.game_participation
  FOR EACH ROW EXECUTE FUNCTION app.advance_read_generation('participation');
CREATE TRIGGER reset_generation AFTER TRUNCATE ON app.game_participation
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('participation');
COMMIT;
