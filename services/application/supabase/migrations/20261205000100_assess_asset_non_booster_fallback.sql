-- Allow app.assess_asset(uuid) to value non-booster card printings (e.g. starter,
-- Commander, Jumpstart, or promo printings not directly inside a qualified booster slot)
-- so marketplace listings and trades for those cards can settle cleanly instead of
-- raising a 23514 exception.
--
-- Valuation precedence for card assets:
-- 1. Direct qualified booster slot valuation for asset.printing_id (unchanged).
-- 2. Qualified booster slot valuation for any other printing of the same definition_id.
-- 3. Printing reference_price_usd (1 USD = 200 coins, matching $5 standard booster = 1,000 coins; min 1 coin).
-- 4. Deterministic rarity fallback (common=50, uncommon=150, rare=500, mythic=1500, other=100).

CREATE OR REPLACE FUNCTION app.assess_asset(p_asset uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  asset app.asset_definition;
  recipe app.booster_recipe;
  candidate record;
  quote jsonb;
  expected app.exact_value;
  value app.exact_value;
  best app.exact_value;
  basis jsonb;
  count_outputs numeric;
  v_printing app.printing;
  v_fallback_coins numeric;
BEGIN
  SELECT * INTO STRICT asset FROM app.asset_definition WHERE id = p_asset;

  IF asset.kind = 'coin' THEN
    IF asset.currency_key <> 'coin' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'unsupported coin definition';
    END IF;
    RETURN jsonb_build_object(
      'value', app.value_json(app.value_make(1, 1)),
      'basis', jsonb_build_object('kind', 'coin')
    );
  ELSIF asset.kind = 'pack' THEN
    quote := app.quote_packs(asset.recipe_id, 1);
    RETURN jsonb_build_object(
      'value', app.value_json(app.value_make((quote->>'unitPrice')::numeric, 1)),
      'basis', quote
    );
  END IF;

  -- 1. Direct qualified booster recipe valuation for this exact printing.
  FOR recipe IN
    SELECT DISTINCT r.*
    FROM app.booster_recipe r
    JOIN app.booster_product p ON p.id = r.product_id
    JOIN app.booster_slot s ON s.recipe_id = r.id
    JOIN app.booster_slot_card c ON c.slot_id = s.id
    WHERE r.qualified_at IS NOT NULL
      AND p.current_pricing_policy_id IS NOT NULL
      AND c.printing_id = asset.printing_id
    ORDER BY r.product_id, r.id
  LOOP
    expected := app.value_make(0, 1);
    FOR candidate IN
      SELECT c.id
      FROM app.booster_slot_card c
      JOIN app.booster_slot s ON s.id = c.slot_id
      WHERE s.recipe_id = recipe.id AND c.printing_id = asset.printing_id
      ORDER BY c.id
    LOOP
      expected := app.value_add(expected, app.slot_expected(candidate.id));
    END LOOP;
    SELECT count(DISTINCT c.printing_id) INTO count_outputs
    FROM app.booster_slot_card c
    JOIN app.booster_slot s ON s.id = c.slot_id
    WHERE s.recipe_id = recipe.id;
    quote := app.quote_packs(recipe.id, 1);
    value := app.value_make(
      (quote->>'unitPrice')::numeric * expected.denominator,
      count_outputs * expected.numerator
    );
    IF best IS NULL OR app.value_less(value, best) THEN
      best := value;
      basis := jsonb_build_object(
        'quote', quote,
        'recipeQualification', recipe.qualification_ref,
        'candidateCount', count_outputs::text,
        'expectedCopies', app.value_json(expected)
      );
    END IF;
  END LOOP;

  -- 2. Fallback: qualified booster recipe valuation via another printing of the same card definition.
  IF best IS NULL AND asset.printing_id IS NOT NULL THEN
    SELECT * INTO v_printing FROM app.printing WHERE id = asset.printing_id;
    IF FOUND THEN
      FOR recipe IN
        SELECT DISTINCT r.*
        FROM app.booster_recipe r
        JOIN app.booster_product p ON p.id = r.product_id
        JOIN app.booster_slot s ON s.recipe_id = r.id
        JOIN app.booster_slot_card c ON c.slot_id = s.id
        JOIN app.printing alt ON alt.id = c.printing_id
        WHERE r.qualified_at IS NOT NULL
          AND p.current_pricing_policy_id IS NOT NULL
          AND alt.definition_id = v_printing.definition_id
        ORDER BY r.product_id, r.id
      LOOP
        expected := app.value_make(0, 1);
        FOR candidate IN
          SELECT c.id
          FROM app.booster_slot_card c
          JOIN app.booster_slot s ON s.id = c.slot_id
          JOIN app.printing alt ON alt.id = c.printing_id
          WHERE s.recipe_id = recipe.id AND alt.definition_id = v_printing.definition_id
          ORDER BY c.id
        LOOP
          expected := app.value_add(expected, app.slot_expected(candidate.id));
        END LOOP;
        SELECT count(DISTINCT c.printing_id) INTO count_outputs
        FROM app.booster_slot_card c
        JOIN app.booster_slot s ON s.id = c.slot_id
        WHERE s.recipe_id = recipe.id;
        quote := app.quote_packs(recipe.id, 1);
        value := app.value_make(
          (quote->>'unitPrice')::numeric * expected.denominator,
          count_outputs * expected.numerator
        );
        IF best IS NULL OR app.value_less(value, best) THEN
          best := value;
          basis := jsonb_build_object(
            'kind', 'definition_reprint_pack_basis',
            'quote', quote,
            'recipeQualification', recipe.qualification_ref,
            'candidateCount', count_outputs::text,
            'expectedCopies', app.value_json(expected)
          );
        END IF;
      END LOOP;

      -- 3. Fallback: Scryfall reference_price_usd (1 USD = 200 coins, matching $5.00 standard booster = 1,000 coins; min 1 coin).
      IF best IS NULL AND v_printing.reference_price_usd IS NOT NULL AND v_printing.reference_price_usd > 0 THEN
        v_fallback_coins := GREATEST(1, ROUND(v_printing.reference_price_usd * 200));
        best := app.value_make(v_fallback_coins, 1);
        basis := jsonb_build_object(
          'kind', 'reference_price_usd',
          'usd', v_printing.reference_price_usd::text,
          'coinsPerUsd', '200',
          'printingId', v_printing.id::text
        );
      END IF;

      -- 4. Fallback: deterministic rarity baseline when no pack slot or USD reference exists.
      IF best IS NULL THEN
        v_fallback_coins := CASE lower(coalesce(v_printing.rarity, ''))
          WHEN 'common' THEN 50
          WHEN 'uncommon' THEN 150
          WHEN 'rare' THEN 500
          WHEN 'mythic' THEN 1500
          ELSE 100
        END;
        best := app.value_make(v_fallback_coins, 1);
        basis := jsonb_build_object(
          'kind', 'rarity_fallback',
          'rarity', coalesce(v_printing.rarity, 'unknown'),
          'printingId', v_printing.id::text
        );
      END IF;
    END IF;
  END IF;

  IF best IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'asset has no qualified pack valuation basis';
  END IF;

  RETURN jsonb_build_object('value', app.value_json(best), 'basis', basis);
END
$function$;
