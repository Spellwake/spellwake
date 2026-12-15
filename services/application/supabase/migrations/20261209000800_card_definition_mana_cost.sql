BEGIN;

-- Persist printed Scryfall mana_cost (e.g. "{1}{U}") on app.card_definition so
-- both production Scryfall sync (`automation_sync.rs`) and local seeding expose
-- mana cost pips in Deck Builder, Cube Builder, and Limited Deckbuilding.
ALTER TABLE app.card_definition
  ADD COLUMN IF NOT EXISTS mana_cost text;

-- Backfill app.card_definition.mana_cost from any face characteristics_ref that
-- already carries mana_cost.
UPDATE app.card_definition d
SET mana_cost = sub.mana_cost
FROM (
  SELECT DISTINCT ON (r.definition_id)
    r.definition_id,
    nullif(btrim((f.characteristics_ref::jsonb)->>'mana_cost'), '') AS mana_cost
  FROM app.card_definition_revision r
  JOIN app.card_face f ON f.definition_revision_id = r.id
  WHERE f.face_index = 0
    AND f.characteristics_ref LIKE '{%'
    AND (f.characteristics_ref::jsonb) ? 'mana_cost'
  ORDER BY r.definition_id, r.id DESC
) sub
WHERE d.id = sub.definition_id
  AND d.mana_cost IS NULL
  AND sub.mana_cost IS NOT NULL;

-- Ensure app.card_printing_rich_json always merges app.card_definition.mana_cost
-- into face 0's JSON characteristicsRef when absent, without violating
-- accepted-face immutability triggers.
CREATE OR REPLACE FUNCTION app.card_printing_rich_json(p_printing_id uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH latest_legality AS (
    SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
  )
  SELECT jsonb_build_object(
    'printingId', p.id,
    'definitionId', d.id,
    'oracleRef', d.oracle_ref,
    'name', d.name,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'imageUrl', app.printing_art_url(p.image_ref, p.external_printing_ref),
    'setId', s.id,
    'setName', s.name,
    'setCode', COALESCE(NULLIF(btrim(s.code), ''), s.external_set_ref),
    'rulesTextRef', rev.rules_text_ref,
    'faces', COALESCE((
      SELECT jsonb_agg(
        jsonb_build_object(
          'faceIndex', f.face_index,
          'name', f.name,
          'characteristicsRef',
          CASE
            WHEN f.face_index = 0
              AND d.mana_cost IS NOT NULL
              AND f.characteristics_ref LIKE '{%'
              AND NOT ((f.characteristics_ref::jsonb) ? 'mana_cost')
            THEN (f.characteristics_ref::jsonb || jsonb_build_object('mana_cost', d.mana_cost))::text
            ELSE f.characteristics_ref
          END
        ) ORDER BY f.face_index
      )
      FROM app.card_face f
      WHERE f.definition_revision_id = rev.id
    ), '[]'::jsonb),
    'legalities', COALESCE((
      SELECT jsonb_object_agg(fmt.key, cl.status)
      FROM app.card_legality cl
      JOIN app.format fmt ON fmt.id = cl.format_id
      JOIN latest_legality ll ON ll.id = cl.legality_revision_id
      WHERE cl.definition_id = d.id
    ), '{}'::jsonb)
  )
  FROM app.printing p
  JOIN app.card_definition d ON d.id = p.definition_id
  JOIN app.card_set s ON s.id = p.set_id
  LEFT JOIN LATERAL (
    SELECT r.id, r.rules_text_ref
    FROM app.card_definition_revision r
    WHERE r.definition_id = d.id
      AND app.catalogue_source_visible(r.catalogue_receipt_id)
    ORDER BY r.id DESC
    LIMIT 1
  ) rev ON TRUE
  WHERE p.id = p_printing_id
    AND app.catalogue_source_visible(p.catalogue_receipt_id)
    AND app.catalogue_source_visible(d.catalogue_receipt_id)
    AND app.catalogue_source_visible(s.catalogue_receipt_id)
$$;

-- Update dynamic Scryfall sync RPC to persist manaCost on app.card_definition
-- and keep seeded face 0 characteristics_ref in sync.
CREATE OR REPLACE FUNCTION app.upsert_dynamic_catalogue_cards(
  p_definitions jsonb,
  p_printings jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  item jsonb;
  defs_upserted integer := 0;
  printings_upserted integer := 0;
  v_oracle_ref text;
  v_name text;
  v_mana_cost text;
  v_def_id uuid;
  v_set_id uuid;
  v_ext_printing_ref text;
  v_finish text;
  v_rarity text;
BEGIN
  IF jsonb_typeof(p_definitions) IS DISTINCT FROM 'array'
     OR jsonb_typeof(p_printings) IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'definitions and printings arrays required';
  END IF;

  FOR item IN SELECT * FROM jsonb_array_elements(p_definitions) LOOP
    v_oracle_ref := nullif(btrim(item->>'oracleRef'), '');
    v_name := nullif(btrim(item->>'name'), '');
    v_mana_cost := nullif(btrim(item->>'manaCost'), '');
    IF v_oracle_ref IS NULL OR v_name IS NULL THEN
      CONTINUE;
    END IF;

    INSERT INTO app.card_definition (
      oracle_ref,
      name,
      is_game_changer,
      ub_only_oracle,
      type_line,
      mana_cost,
      mana_value,
      colors,
      color_identity,
      edhrec_rank,
      stage1_parsed,
      stage2_playable,
      compiler_revision,
      support_checked_at
    ) VALUES (
      v_oracle_ref,
      v_name,
      COALESCE((item->>'isGameChanger')::boolean, false),
      COALESCE((item->>'ubOnlyOracle')::boolean, false),
      nullif(btrim(item->>'typeLine'), ''),
      v_mana_cost,
      (nullif(btrim(item->>'manaValue'), ''))::numeric(10,2),
      CASE WHEN jsonb_typeof(item->'colors') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'colors'))
        ELSE NULL END,
      CASE WHEN jsonb_typeof(item->'colorIdentity') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'colorIdentity'))
        ELSE NULL END,
      (nullif(btrim(item->>'edhrecRank'), ''))::integer,
      (item->>'stage1Parsed')::boolean,
      (item->>'stage2Playable')::boolean,
      nullif(btrim(item->>'compilerRevision'), ''),
      clock_timestamp()
    )
    ON CONFLICT (oracle_ref) DO UPDATE
    SET name = EXCLUDED.name,
        is_game_changer = EXCLUDED.is_game_changer,
        ub_only_oracle = EXCLUDED.ub_only_oracle,
        type_line = COALESCE(EXCLUDED.type_line, app.card_definition.type_line),
        mana_cost = COALESCE(EXCLUDED.mana_cost, app.card_definition.mana_cost),
        mana_value = COALESCE(EXCLUDED.mana_value, app.card_definition.mana_value),
        colors = COALESCE(EXCLUDED.colors, app.card_definition.colors),
        color_identity = COALESCE(EXCLUDED.color_identity, app.card_definition.color_identity),
        edhrec_rank = COALESCE(EXCLUDED.edhrec_rank, app.card_definition.edhrec_rank),
        stage1_parsed = EXCLUDED.stage1_parsed,
        stage2_playable = EXCLUDED.stage2_playable,
        compiler_revision = EXCLUDED.compiler_revision,
        support_checked_at = clock_timestamp()
    RETURNING id INTO v_def_id;

    IF v_mana_cost IS NOT NULL AND v_def_id IS NOT NULL THEN
      UPDATE app.card_face f
      SET characteristics_ref = (
        f.characteristics_ref::jsonb || jsonb_build_object('mana_cost', v_mana_cost)
      )::text
      FROM app.card_definition_revision r
      WHERE f.definition_revision_id = r.id
        AND r.definition_id = v_def_id
        AND r.catalogue_receipt_id IS NULL
        AND f.face_index = 0
        AND f.characteristics_ref LIKE '{%'
        AND COALESCE((f.characteristics_ref::jsonb)->>'mana_cost', '') IS DISTINCT FROM v_mana_cost;
    END IF;

    defs_upserted := defs_upserted + 1;
  END LOOP;

  FOR item IN SELECT * FROM jsonb_array_elements(p_printings) LOOP
    v_oracle_ref := nullif(btrim(item->>'oracleRef'), '');
    v_ext_printing_ref := nullif(btrim(item->>'externalPrintingRef'), '');
    v_finish := COALESCE(nullif(btrim(item->>'finish'), ''), 'nonfoil');
    v_rarity := COALESCE(nullif(btrim(item->>'rarity'), ''), 'common');

    IF v_oracle_ref IS NULL OR v_ext_printing_ref IS NULL THEN
      CONTINUE;
    END IF;

    SELECT id INTO v_def_id FROM app.card_definition WHERE oracle_ref = v_oracle_ref;
    SELECT id INTO v_set_id FROM app.card_set WHERE lower(code) = lower(btrim(COALESCE(item->>'setCode', '')));

    IF v_def_id IS NULL OR v_set_id IS NULL THEN
      CONTINUE;
    END IF;

    INSERT INTO app.printing (
      definition_id,
      set_id,
      external_printing_ref,
      rarity,
      finish,
      image_ref,
      collector_number,
      language,
      is_universes_beyond,
      promo_types,
      border_color,
      layout,
      square_corners,
      back_image_ref,
      frame_effects,
      reference_price_usd
    ) VALUES (
      v_def_id,
      v_set_id,
      v_ext_printing_ref,
      v_rarity,
      v_finish,
      nullif(btrim(item->>'imageRef'), ''),
      nullif(btrim(item->>'collectorNumber'), ''),
      COALESCE(nullif(btrim(item->>'language'), ''), 'en'),
      COALESCE((item->>'isUniversesBeyond')::boolean, false),
      CASE WHEN jsonb_typeof(item->'promoTypes') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'promoTypes'))
        ELSE NULL END,
      nullif(btrim(item->>'borderColor'), ''),
      nullif(btrim(item->>'layout'), ''),
      COALESCE((item->>'squareCorners')::boolean, false),
      nullif(btrim(item->>'backImageRef'), ''),
      CASE WHEN jsonb_typeof(item->'frameEffects') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'frameEffects'))
        ELSE NULL END,
      (nullif(btrim(item->>'referencePriceUsd'), ''))::numeric(12,2)
    )
    ON CONFLICT (external_printing_ref, finish) DO UPDATE
    SET rarity = EXCLUDED.rarity,
        image_ref = COALESCE(EXCLUDED.image_ref, app.printing.image_ref),
        collector_number = COALESCE(EXCLUDED.collector_number, app.printing.collector_number),
        is_universes_beyond = EXCLUDED.is_universes_beyond,
        promo_types = COALESCE(EXCLUDED.promo_types, app.printing.promo_types),
        border_color = COALESCE(EXCLUDED.border_color, app.printing.border_color),
        layout = COALESCE(EXCLUDED.layout, app.printing.layout),
        square_corners = EXCLUDED.square_corners,
        back_image_ref = COALESCE(EXCLUDED.back_image_ref, app.printing.back_image_ref),
        frame_effects = COALESCE(EXCLUDED.frame_effects, app.printing.frame_effects),
        reference_price_usd = COALESCE(EXCLUDED.reference_price_usd, app.printing.reference_price_usd);

    printings_upserted := printings_upserted + 1;
  END LOOP;

  RETURN jsonb_build_object(
    'definitionsUpserted', defs_upserted,
    'printingsUpserted', printings_upserted
  );
END $$;

REVOKE ALL ON FUNCTION app.upsert_dynamic_catalogue_cards(jsonb, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.upsert_dynamic_catalogue_cards(jsonb, jsonb)
  TO service_role;

COMMIT;
