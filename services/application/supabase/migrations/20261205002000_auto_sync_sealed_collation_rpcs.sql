-- Service-role RPCs enabling automatic per-set MTGJSON v5 booster collation & pack-order sync
-- inside `services/application/src/automation_sync.rs` (`sync_mtgjson_sealed`).

CREATE OR REPLACE FUNCTION app.list_uncollated_sealed_products(p_limit integer DEFAULT 12)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_limit integer := LEAST(GREATEST(COALESCE(p_limit, 12), 1), 50);
  v_result jsonb;
BEGIN
  WITH target_sets AS (
    SELECT DISTINCT upper(sp.set_code) AS set_code
    FROM app.sealed_product sp
    WHERE sp.active
      AND NOT sp.is_container
      AND sp.booster_config_json IS NULL
      AND sp.product_line IN (
        'draft_booster',
        'play_booster',
        'set_booster',
        'collector_booster',
        'jumpstart_booster',
        'theme_booster',
        'promo_pack',
        'tournament_pack',
        'prerelease_pack'
      )
    ORDER BY 1
    LIMIT v_limit
  )
  SELECT COALESCE(
    jsonb_agg(
      jsonb_build_object(
        'setCode', ts.set_code,
        'products', (
          SELECT COALESCE(
            jsonb_agg(
              jsonb_build_object(
                'id', sp.id,
                'skuKey', sp.sku_key,
                'title', sp.title,
                'productLine', sp.product_line
              )
              ORDER BY sp.sku_key
            ),
            '[]'::jsonb
          )
          FROM app.sealed_product sp
          WHERE sp.active
            AND NOT sp.is_container
            AND sp.booster_config_json IS NULL
            AND upper(sp.set_code) = ts.set_code
        ),
        'printings', (
          SELECT COALESCE(
            jsonb_agg(
              jsonb_build_object(
                'id', p.id,
                'scryfallId', lower(regexp_replace(p.external_printing_ref, '^scryfall:', '', 'i')),
                'finish', lower(p.finish)
              )
            ),
            '[]'::jsonb
          )
          FROM app.printing p
          JOIN app.card_set cs ON cs.id = p.set_id
          WHERE upper(cs.code) = ts.set_code
            AND p.external_printing_ref IS NOT NULL
        )
      )
      ORDER BY ts.set_code
    ),
    '[]'::jsonb
  )
  INTO v_result
  FROM target_sets ts;

  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION app.upsert_sealed_product_collation(p_payload jsonb)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_sp_id uuid;
  v_set_code text;
  v_config jsonb;
  v_sheet jsonb;
  v_sheets_upserted integer := 0;
BEGIN
  IF jsonb_typeof(p_payload) IS DISTINCT FROM 'object' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'collation payload object required';
  END IF;

  v_sp_id := (p_payload->>'sealedProductId')::uuid;
  v_config := p_payload->'boosterConfig';

  IF v_sp_id IS NULL OR jsonb_typeof(v_config) IS DISTINCT FROM 'object'
     OR jsonb_typeof(p_payload->'sheets') IS DISTINCT FROM 'array'
     OR jsonb_array_length(p_payload->'sheets') = 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid sealed product collation payload';
  END IF;

  SELECT upper(set_code) INTO STRICT v_set_code
  FROM app.sealed_product
  WHERE id = v_sp_id AND active AND NOT is_container;

  FOR v_sheet IN SELECT value FROM jsonb_array_elements(p_payload->'sheets') LOOP
    INSERT INTO app.sealed_product_sheet (
      sealed_product_id,
      sheet_key,
      entries_json,
      total_weight,
      is_foil,
      finish_kind,
      is_fixed,
      balance_colors,
      allow_duplicates,
      reveal_chapter
    ) VALUES (
      v_sp_id,
      btrim(v_sheet->>'sheetKey'),
      v_sheet->'entries',
      GREATEST(1, (v_sheet->>'totalWeight')::bigint),
      COALESCE((v_sheet->>'isFoil')::boolean, false),
      COALESCE(v_sheet->>'finishKind', 'nonfoil'),
      COALESCE((v_sheet->>'isFixed')::boolean, false),
      COALESCE((v_sheet->>'balanceColors')::boolean, false),
      COALESCE((v_sheet->>'allowDuplicates')::boolean, false),
      GREATEST(0, COALESCE((v_sheet->>'revealChapter')::smallint, 0))
    )
    ON CONFLICT (sealed_product_id, sheet_key) DO UPDATE SET
      entries_json = EXCLUDED.entries_json,
      total_weight = EXCLUDED.total_weight,
      is_foil = EXCLUDED.is_foil,
      finish_kind = EXCLUDED.finish_kind,
      is_fixed = EXCLUDED.is_fixed,
      balance_colors = EXCLUDED.balance_colors,
      allow_duplicates = EXCLUDED.allow_duplicates,
      reveal_chapter = EXCLUDED.reveal_chapter;
    v_sheets_upserted := v_sheets_upserted + 1;
  END LOOP;

  UPDATE app.sealed_product
  SET booster_config_json = v_config
  WHERE id = v_sp_id;

  -- Link any matching booster_product row that is not yet linked to a sealed_product.
  UPDATE app.booster_product bp
  SET sealed_product_id = v_sp_id
  FROM app.card_set cs, app.sealed_product sp
  WHERE bp.set_id = cs.id
    AND sp.id = v_sp_id
    AND bp.sealed_product_id IS NULL
    AND upper(cs.code) = v_set_code
    AND sp.sku_key NOT LIKE '%promo%'
    AND sp.sku_key NOT LIKE '%sample%'
    AND sp.sku_key NOT LIKE '%value%'
    AND sp.sku_key NOT LIKE '%nightmare%'
    AND (
      (lower(bp.name) LIKE '%play booster%' AND sp.product_line = 'play_booster')
      OR (lower(bp.name) LIKE '%collector booster%' AND sp.product_line = 'collector_booster')
      OR (lower(bp.name) LIKE '%set booster%' AND sp.product_line = 'set_booster')
      OR (lower(bp.name) LIKE '%draft booster%' AND sp.product_line = 'draft_booster')
      OR (lower(bp.name) LIKE '%booster pack%' AND sp.product_line IN ('draft_booster', 'play_booster'))
    );

  UPDATE app.automated_release_schedule
  SET has_verified_collation_sheets = true,
      updated_at = clock_timestamp()
  WHERE set_code = v_set_code;

  RETURN v_sheets_upserted;
END;
$$;

REVOKE ALL ON FUNCTION
  app.list_uncollated_sealed_products(integer),
  app.upsert_sealed_product_collation(jsonb)
FROM PUBLIC, anon, authenticated, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.list_uncollated_sealed_products(integer),
  app.upsert_sealed_product_collation(jsonb)
TO service_role;
