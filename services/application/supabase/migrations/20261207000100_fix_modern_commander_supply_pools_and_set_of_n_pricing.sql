-- Fix modern 2025+ Commander / supplemental supply pools that were seeded at
-- historical out-of-print baseline sizes (~191-239 pack-units) instead of the
-- canonical 65% supplemental pool size (2,409 pack-units), which caused
-- `quote_set_pool_sku_coins` to apply a ~4.4x vintage scarcity multiplier
-- (~40,490 coins for a single brand-new Commander Deck).
--
-- Also scale "Set of N" multi-deck container SKUs so their base_price_coins
-- and pack_equivalent_units reflect N decks instead of 1 deck.

BEGIN;

-- 1. Upgrade active 2025+ Commander & draft_innovation pools from historical ~191/239
--    to canonical 65% supplemental baseline (2,409 pack-units), preserving units sold.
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
FROM app.card_set cs
WHERE upper(cs.code) = upper(p.set_code)
  AND p.state = 'active'
  AND cs.released_at >= DATE '2025-01-01'
  AND cs.set_type IN ('commander', 'draft_innovation')
  AND p.relative_supply_ratio_bps = 6500
  AND p.normal_pack_units < 2409;

-- 2. Scale "Set of N" commander_deck container SKUs that still carry single-deck
--    base_price_coins / pack_equivalent_units (e.g. Set of 4 priced at 9,000 instead of 36,000).
UPDATE app.sealed_product
SET
  pack_equivalent_units = 9 * pack_count,
  base_price_coins = 9000 * pack_count,
  msrp_usd_cents = 4500 * pack_count
WHERE active
  AND is_container
  AND product_line = 'commander_deck'
  AND title ~* '\mSet of [0-9]+\M'
  AND pack_count BETWEEN 2 AND 12
  AND pack_equivalent_units <= 9;

COMMIT;
