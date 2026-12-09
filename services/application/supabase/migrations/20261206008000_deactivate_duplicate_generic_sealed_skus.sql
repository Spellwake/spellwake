-- Deactivate legacy generic synthetic sealed_product SKUs (`{set}-booster-box`,
-- `{set}-bundle`, `{set}-commander-deck`) whenever authentic MTGJSON products
-- already exist for the same `(set_code, product_line)`.
-- Existing inventory referencing these SKUs remains intact and openable; only
-- new Supply Shop offers (`WHERE sp.active`) are deduplicated.
BEGIN;

UPDATE app.sealed_product sp
SET active = false
WHERE sp.active
  AND sp.sku_key ~ ('^' || lower(sp.set_code) || '-(booster-box|bundle|commander-deck)$')
  AND EXISTS (
    SELECT 1
    FROM app.sealed_product real_sp
    WHERE upper(real_sp.set_code) = upper(sp.set_code)
      AND real_sp.product_line = sp.product_line
      AND real_sp.id <> sp.id
      AND real_sp.active
      AND real_sp.sku_key !~ ('^' || lower(sp.set_code) || '-(booster-box|bundle|commander-deck)$')
  );

COMMIT;
