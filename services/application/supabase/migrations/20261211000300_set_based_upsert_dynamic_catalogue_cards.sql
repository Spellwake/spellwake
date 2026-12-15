-- Optimize app.upsert_dynamic_catalogue_cards from row-by-row PL/pgSQL loops
-- (~1,500 sequential SQL statements per 500-printing chunk) into set-based
-- bulk upserts so hosted Supabase PostgREST RPCs stay well inside statement
-- and gateway timeouts during full Scryfall catalog syncs.
-- Also harden NOT NULL array defaults (colors, color_identity, promo_types,
-- frame_effects), deduplicate keys within a batch, and guard numeric/length
-- bounds so a single quirky Scryfall record cannot abort an entire chunk.
BEGIN;

CREATE OR REPLACE FUNCTION app.upsert_dynamic_catalogue_cards(
  p_definitions jsonb,
  p_printings jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  defs_upserted integer := 0;
  printings_upserted integer := 0;
  now_ts timestamptz := clock_timestamp();
BEGIN
  IF jsonb_typeof(p_definitions) IS DISTINCT FROM 'array'
     OR jsonb_typeof(p_printings) IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'definitions and printings arrays required';
  END IF;

  IF jsonb_array_length(p_definitions) > 0 THEN
    WITH raw_defs AS (
      SELECT
        ord,
        nullif(btrim(item->>'oracleRef'), '') AS oracle_ref,
        nullif(btrim(item->>'name'), '') AS name,
        COALESCE((item->>'isGameChanger')::boolean, false) AS is_game_changer,
        COALESCE((item->>'ubOnlyOracle')::boolean, false) AS ub_only_oracle,
        nullif(btrim(item->>'typeLine'), '') AS type_line,
        nullif(btrim(item->>'manaCost'), '') AS mana_cost,
        CASE
          WHEN nullif(btrim(item->>'manaValue'), '') ~ '^[0-9]+(\.[0-9]+)?$'
          THEN (btrim(item->>'manaValue'))::numeric(10,2)
          ELSE NULL
        END AS mana_value,
        CASE
          WHEN jsonb_typeof(item->'colors') = 'array'
          THEN ARRAY(SELECT jsonb_array_elements_text(item->'colors'))
          ELSE ARRAY[]::text[]
        END AS colors,
        CASE
          WHEN jsonb_typeof(item->'colorIdentity') = 'array'
          THEN ARRAY(SELECT jsonb_array_elements_text(item->'colorIdentity'))
          ELSE ARRAY[]::text[]
        END AS color_identity,
        CASE
          WHEN nullif(btrim(item->>'edhrecRank'), '') ~ '^[0-9]+$'
          THEN (btrim(item->>'edhrecRank'))::integer
          ELSE NULL
        END AS edhrec_rank,
        (item->>'stage1Parsed')::boolean AS stage1_parsed,
        (item->>'stage2Playable')::boolean AS stage2_playable,
        left(nullif(btrim(item->>'compilerRevision'), ''), 128) AS compiler_revision
      FROM jsonb_array_elements(p_definitions) WITH ORDINALITY AS elem(item, ord)
    ),
    dedup_defs AS (
      SELECT DISTINCT ON (oracle_ref)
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
        compiler_revision
      FROM raw_defs
      WHERE oracle_ref IS NOT NULL AND name IS NOT NULL
      ORDER BY oracle_ref, ord DESC
    ),
    upserted AS (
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
      )
      SELECT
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
        now_ts
      FROM dedup_defs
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
          support_checked_at = now_ts
      RETURNING id, mana_cost
    ),
    updated_faces AS (
      UPDATE app.card_face f
      SET characteristics_ref = (
        f.characteristics_ref::jsonb || jsonb_build_object('mana_cost', u.mana_cost)
      )::text
      FROM upserted u
      JOIN app.card_definition_revision r
        ON r.definition_id = u.id
       AND r.catalogue_receipt_id IS NULL
      WHERE u.mana_cost IS NOT NULL
        AND f.definition_revision_id = r.id
        AND f.face_index = 0
        AND f.characteristics_ref LIKE '{%'
        AND COALESCE((f.characteristics_ref::jsonb)->>'mana_cost', '') IS DISTINCT FROM u.mana_cost
      RETURNING 1
    )
    SELECT count(*) INTO defs_upserted FROM upserted;
  END IF;

  IF jsonb_array_length(p_printings) > 0 THEN
    WITH raw_printings AS (
      SELECT
        ord,
        nullif(btrim(item->>'oracleRef'), '') AS oracle_ref,
        lower(btrim(COALESCE(item->>'setCode', ''))) AS set_code_lower,
        nullif(btrim(item->>'externalPrintingRef'), '') AS external_printing_ref,
        COALESCE(nullif(btrim(item->>'rarity'), ''), 'common') AS rarity,
        COALESCE(nullif(btrim(item->>'finish'), ''), 'nonfoil') AS finish,
        nullif(btrim(item->>'imageRef'), '') AS image_ref,
        left(nullif(btrim(item->>'collectorNumber'), ''), 128) AS collector_number,
        left(COALESCE(nullif(btrim(item->>'language'), ''), 'en'), 16) AS language,
        COALESCE((item->>'isUniversesBeyond')::boolean, false) AS is_universes_beyond,
        CASE
          WHEN jsonb_typeof(item->'promoTypes') = 'array'
          THEN ARRAY(SELECT jsonb_array_elements_text(item->'promoTypes'))
          ELSE ARRAY[]::text[]
        END AS promo_types,
        nullif(btrim(item->>'borderColor'), '') AS border_color,
        nullif(btrim(item->>'layout'), '') AS layout,
        COALESCE((item->>'squareCorners')::boolean, false) AS square_corners,
        nullif(btrim(item->>'backImageRef'), '') AS back_image_ref,
        CASE
          WHEN jsonb_typeof(item->'frameEffects') = 'array'
          THEN ARRAY(SELECT jsonb_array_elements_text(item->'frameEffects'))
          ELSE ARRAY[]::text[]
        END AS frame_effects,
        CASE
          WHEN nullif(btrim(item->>'referencePriceUsd'), '') ~ '^[0-9]{1,10}(\.[0-9]+)?$'
          THEN (btrim(item->>'referencePriceUsd'))::numeric(12,2)
          ELSE NULL
        END AS reference_price_usd
      FROM jsonb_array_elements(p_printings) WITH ORDINALITY AS elem(item, ord)
    ),
    resolved_printings AS (
      SELECT DISTINCT ON (rp.external_printing_ref, rp.finish)
        d.id AS definition_id,
        s.id AS set_id,
        rp.external_printing_ref,
        rp.rarity,
        rp.finish,
        rp.image_ref,
        rp.collector_number,
        rp.language,
        rp.is_universes_beyond,
        rp.promo_types,
        rp.border_color,
        rp.layout,
        rp.square_corners,
        rp.back_image_ref,
        rp.frame_effects,
        rp.reference_price_usd
      FROM raw_printings rp
      JOIN app.card_definition d ON d.oracle_ref = rp.oracle_ref
      JOIN app.card_set s ON lower(s.code) = rp.set_code_lower
      WHERE rp.oracle_ref IS NOT NULL
        AND rp.external_printing_ref IS NOT NULL
      ORDER BY rp.external_printing_ref, rp.finish, rp.ord DESC
    ),
    upserted_printings AS (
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
      )
      SELECT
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
      FROM resolved_printings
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
          reference_price_usd = COALESCE(EXCLUDED.reference_price_usd, app.printing.reference_price_usd)
      RETURNING 1
    )
    SELECT count(*) INTO printings_upserted FROM upserted_printings;
  END IF;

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
