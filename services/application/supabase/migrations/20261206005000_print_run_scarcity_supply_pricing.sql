-- Add automatic print-run scarcity pricing to `app.quote_set_pool_sku_coins` while
-- preserving quarter-over-quarter carryover clearance discounts (`max(3/5, N / W)`)
-- and Smooth V2 intra-drop depletion scaling (1.0x -> 3.5x).
--
-- Print-run scarcity compares a set's normal print run `N` against a flagship Standard
-- reference print run (`3708` pack-units):
--   print_scarcity_bps(N) = clamp(floor(sqrt(floor(3708 * 100_000_000 / N))), 10000, 50000)
--   - Flagship Standard (N >= 3708): 1.00x (1,000 coins; discounts to 600 if W > N)
--   - Mid supplemental (N = 2409):   ~1.24x (~1,241 coins)
--   - Small Masters / Zeta (N = 927): 2.00x (2,000 coins)
--   - Vintage / Alpha (N = 103):      5.00x cap (5,000 coins on Day 1 -> ~17,500 at tail)

BEGIN;

CREATE OR REPLACE FUNCTION app.quote_set_pool_sku_coins(
  p_base_price_coins numeric,
  p_pack_equivalent_units integer,
  p_quantity integer,
  p_starting_units bigint,
  p_remaining_units bigint,
  p_normal_units bigint DEFAULT NULL::bigint
) RETURNS numeric
LANGUAGE plpgsql IMMUTABLE SET search_path TO '' AS $function$
DECLARE
  units_needed bigint := p_pack_equivalent_units::bigint * p_quantity::bigint;
  w numeric := p_starting_units::numeric;
  n numeric := coalesce(p_normal_units, p_starting_units)::numeric;
  flagship_ref constant numeric := 3708;
  print_scarcity_den constant numeric := 10000;
  print_scarcity_num numeric;
  carryover_num numeric;
  carryover_den numeric;
  r numeric;
  m_num numeric;
  m_den numeric;
  step_num numeric;
  step_den numeric;
  total_coins numeric := 0;
  i bigint;
BEGIN
  IF p_base_price_coins IS NULL OR p_pack_equivalent_units IS NULL
    OR p_quantity IS NULL OR p_starting_units IS NULL OR p_remaining_units IS NULL
    OR p_base_price_coins <= 0 OR p_pack_equivalent_units <= 0 OR p_quantity <= 0
    OR p_starting_units <= 0 OR n <= 0 OR p_remaining_units < units_needed OR units_needed > 1000
  THEN
    RETURN NULL;
  END IF;

  -- Automatic print-run scarcity multiplier in basis points: clamp(sqrt(3708 / N), 1.00x, 5.00x).
  IF n >= flagship_ref THEN
    print_scarcity_num := print_scarcity_den;
  ELSE
    print_scarcity_num := least(
      50000,
      greatest(
        10000,
        floor(sqrt(floor((flagship_ref * 100000000) / n)))
      )
    );
  END IF;

  -- Bounded carryover / clearance multiplier: max(3/5, N / W).
  IF n * 5 < w * 3 THEN
    carryover_num := 3;
    carryover_den := 5;
  ELSE
    carryover_num := n;
    carryover_den := w;
  END IF;

  FOR i IN 0..(units_needed - 1) LOOP
    r := (p_remaining_units - i)::numeric;
    IF r * 10 >= w * 3 THEN
      m_num := 2 * w - r;
      m_den := w;
    ELSE
      m_num := 21 * w * w - 66 * w * r + 100 * r * r;
      m_den := 6 * w * w;
    END IF;
    step_num := p_base_price_coins * m_num * carryover_num * print_scarcity_num;
    step_den := p_pack_equivalent_units::numeric * m_den * carryover_den * print_scarcity_den;
    total_coins := total_coins + ceil(step_num / step_den);
  END LOOP;

  RETURN total_coins;
END $function$;

COMMIT;
