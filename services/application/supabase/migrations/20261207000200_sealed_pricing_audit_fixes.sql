-- Full sealed-product pricing audit fixes:
-- 1. Upgrade in-print 2024 companion Commander pools (BLC, DSC, FDC, M3C) to the
--    canonical 65% supplemental baseline (2,409 pack-units) and 2026 SLZ to its
--    50% box baseline (1,854 pack-units) so current sets do not carry 4.4x-5.0x
--    vintage Alpha scarcity multipliers.
-- 2. Scale all remaining "Set of N" multi-item containers (precon_deck, prerelease_pack,
--    theme_booster, box_set, duel_deck, starter_kit, secret_lair) so their base_price_coins,
--    pack_equivalent_units, and pack_count reflect N items instead of 1 item.
-- 3. Price 2-card Collector Booster Sample Packs at 1,000 coins / 1 unit instead of
--    5,000 coins / 5 units (full 15-card Collector Booster price).
-- 4. Fix stale 36-pack base_price_coins on CLB/MH2 Set Booster Boxes (18/24 packs)
--    and 18-pack Jumpstart Booster Boxes (DMU, BRO, ONE, MOM, LTR).

BEGIN;

-- 1a. Companion Commander sets for active in-print 2024 sets (BLC, DSC, FDC, M3C)
UPDATE app.set_supply_pool p
SET
  normal_pack_units = 2409,
  starting_pack_units = 2409,
  remaining_pack_units = greatest(0, 2409 - (p.starting_pack_units - p.remaining_pack_units)),
  unlocked_pack_units = 2409,
  priced_remaining_pack_units = CASE
    WHEN p.priced_remaining_pack_units IS NOT NULL
      THEN greatest(0, 2409 - (p.starting_pack_units - p.remaining_pack_units))
    ELSE NULL
  END,
  updated_at = clock_timestamp()
WHERE p.state = 'active'
  AND upper(p.set_code) IN ('BLC', 'DSC', 'FDC', 'M3C')
  AND p.normal_pack_units < 2409;

-- 1b. 2026 SLZ (The Zeta Set, relative_supply_ratio_bps = 5000 -> 1,854 pack-units)
UPDATE app.set_supply_pool p
SET
  normal_pack_units = 1854,
  starting_pack_units = 1854,
  remaining_pack_units = greatest(0, 1854 - (p.starting_pack_units - p.remaining_pack_units)),
  unlocked_pack_units = 1854,
  priced_remaining_pack_units = CASE
    WHEN p.priced_remaining_pack_units IS NOT NULL
      THEN greatest(0, 1854 - (p.starting_pack_units - p.remaining_pack_units))
    ELSE NULL
  END,
  updated_at = clock_timestamp()
WHERE p.state = 'active'
  AND upper(p.set_code) = 'SLZ'
  AND p.normal_pack_units < 1854;

-- 2a. Backfill pack_count on "Set of N" box_set SKUs (Scene Boxes, Retail Tins)
UPDATE app.sealed_product
SET
  pack_count = least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'box_set'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_count IS NULL;

-- 2b. Scale "Set of N" base_price_coins / pack_equivalent_units across all non-commander lines
UPDATE app.sealed_product
SET
  pack_equivalent_units = 3 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  base_price_coins = 3000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  msrp_usd_cents = 1500 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'precon_deck'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_equivalent_units <= 3;

UPDATE app.sealed_product
SET
  pack_count = 6 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  pack_equivalent_units = 6 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  base_price_coins = 6000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  msrp_usd_cents = 3000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'prerelease_pack'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_equivalent_units <= 6;

UPDATE app.sealed_product
SET
  pack_equivalent_units = 2 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  base_price_coins = 1500 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  msrp_usd_cents = 750 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'theme_booster'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_equivalent_units <= 2;

UPDATE app.sealed_product
SET
  pack_equivalent_units = 9 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  base_price_coins = 9000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  msrp_usd_cents = 4500 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'box_set'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_equivalent_units <= 9;

UPDATE app.sealed_product
SET
  pack_equivalent_units = 4 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  base_price_coins = 4000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  msrp_usd_cents = 2000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line IN ('duel_deck', 'starter_kit')
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_equivalent_units <= 4;

UPDATE app.sealed_product
SET
  pack_equivalent_units = 8 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  base_price_coins = 8000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer)),
  msrp_usd_cents = 4000 * least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'secret_lair'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_equivalent_units <= 8;

-- 3. 2-card Collector Booster Sample Packs: 1,000 coins / 1 unit instead of 5,000 / 5
UPDATE app.sealed_product
SET
  pack_equivalent_units = 1,
  base_price_coins = 1000,
  msrp_usd_cents = 500
WHERE active
  AND lower(title) LIKE '%sample pack%'
  AND base_price_coins >= 5000;

-- 4. Fix stale 36-pack base_price_coins on CLB/MH2 Set Booster Boxes & 18-pack Jumpstart Boxes
UPDATE app.sealed_product
SET
  base_price_coins = 32400,
  msrp_usd_cents = 16200
WHERE active
  AND product_line = 'booster_box'
  AND upper(set_code) = 'CLB'
  AND lower(title) LIKE '%set booster box%'
  AND pack_count = 18
  AND base_price_coins > 32400;

UPDATE app.sealed_product
SET
  base_price_coins = 43200,
  msrp_usd_cents = 21600
WHERE active
  AND product_line = 'booster_box'
  AND upper(set_code) = 'MH2'
  AND lower(title) LIKE '%set booster box%'
  AND pack_count = 24
  AND base_price_coins > 43200;

UPDATE app.sealed_product
SET
  base_price_coins = 16200,
  msrp_usd_cents = 8100
WHERE active
  AND product_line = 'booster_box'
  AND upper(set_code) IN ('DMU', 'BRO', 'ONE', 'MOM', 'LTR')
  AND lower(title) LIKE '%jumpstart%'
  AND pack_count = 18
  AND base_price_coins > 18000;

COMMIT;
