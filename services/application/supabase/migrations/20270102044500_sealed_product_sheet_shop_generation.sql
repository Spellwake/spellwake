BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
-- Commit each trigger separately so a waiting deployment never holds a
-- conflicting table lock on another step of a concurrent writer.
CREATE TRIGGER shop_generation AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE
  ON app.sealed_product_sheet FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('shop');
COMMIT;
