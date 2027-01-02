BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
-- Commit each trigger separately so a waiting deployment never holds a
-- conflicting table lock on another step of a concurrent writer.
CREATE TRIGGER shop_generation AFTER INSERT OR UPDATE OF id OR DELETE OR TRUNCATE
  ON app.printing FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('shop');
COMMIT;
