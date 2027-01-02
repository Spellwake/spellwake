BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
-- Commit each trigger separately so a waiting deployment never holds a
-- conflicting table lock on another step of a concurrent writer.
CREATE TRIGGER shop_generation AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE
  ON app.set_supply_pool FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('stock');
CREATE INDEX supply_active_price_epoch ON app.set_supply_pool(price_epoch_started_at)
  WHERE state='active';
COMMIT;
