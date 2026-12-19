-- Persist alternate printing names (`flavor_name` for Godzilla / Universes Beyond
-- reskins and differing per-printing names for Universes Within reprints) on
-- `app.printing`, index them for search and deck import resolution, and expose
-- `flavorName` in catalogue and rich card metadata responses.

BEGIN;

ALTER TABLE app.printing
  ADD COLUMN IF NOT EXISTS flavor_name text
  CHECK (flavor_name IS NULL OR length(flavor_name) BETWEEN 1 AND 256);

GRANT SELECT (flavor_name) ON app.printing TO authenticated;

CREATE INDEX IF NOT EXISTS printing_lower_flavor_name_idx
  ON app.printing (lower(flavor_name))
  WHERE flavor_name IS NOT NULL;

CREATE INDEX IF NOT EXISTS printing_flavor_name_trgm_idx
  ON app.printing USING gin (lower(flavor_name) extensions.gin_trgm_ops)
  WHERE flavor_name IS NOT NULL;

-- 1. Update dynamic Scryfall sync upsert to store `flavor_name` (from Scryfall
--    `flavor_name` or whenever a printing's own `printingName` differs from the
--    canonical `card_definition.name`), while preserving revision and face sync.
CREATE OR REPLACE FUNCTION app.upsert_dynamic_catalogue_cards(
  p_definitions jsonb,
  p_printings jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  defs_upserted integer := 0;
  definition_ids uuid[];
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
      RETURNING id, mana_cost, type_line, name
    ),
    ensured_revisions AS (
      INSERT INTO app.card_definition_revision (definition_id, revision_ref, rules_text_ref)
      SELECT u.id, 'oracle:v1', COALESCE(NULLIF(btrim(u.type_line), ''), u.name)
      FROM upserted u
      WHERE NOT EXISTS (
        SELECT 1 FROM app.card_definition_revision r WHERE r.definition_id = u.id
      )
      ON CONFLICT (definition_id, revision_ref) DO NOTHING
      RETURNING id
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
    SELECT count(*), array_agg(id) INTO defs_upserted, definition_ids FROM upserted;
    PERFORM app.sync_dynamic_card_faces(definition_ids);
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
        END AS reference_price_usd,
        left(nullif(btrim(item->>'flavorName'), ''), 256) AS raw_flavor_name,
        left(nullif(btrim(item->>'printingName'), ''), 256) AS raw_printing_name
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
        rp.reference_price_usd,
        CASE
          WHEN rp.raw_flavor_name IS NOT NULL AND lower(rp.raw_flavor_name) <> lower(d.name)
          THEN rp.raw_flavor_name
          WHEN rp.raw_printing_name IS NOT NULL
            AND COALESCE(rp.layout, '') <> 'reversible_card'
            AND lower(rp.raw_printing_name) <> lower(d.name)
          THEN rp.raw_printing_name
          ELSE NULL
        END AS flavor_name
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
        reference_price_usd,
        flavor_name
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
        reference_price_usd,
        flavor_name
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
          reference_price_usd = COALESCE(EXCLUDED.reference_price_usd, app.printing.reference_price_usd),
          flavor_name = EXCLUDED.flavor_name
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

-- 2. Expose `flavorName` in `app.card_printing_rich_json`.
CREATE OR REPLACE FUNCTION app.card_printing_rich_json(p_printing_id uuid)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
  WITH latest_legality AS (
    SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
  )
  SELECT jsonb_build_object(
    'printingId', p.id,
    'definitionId', d.id,
    'oracleRef', d.oracle_ref,
    'name', d.name,
    'flavorName', p.flavor_name,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'layout', p.layout,
    'isUniversesBeyond', (COALESCE(p.is_universes_beyond, false) OR COALESCE(d.ub_only_oracle, false)),
    'isGameChanger', COALESCE(d.is_game_changer, false),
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
    ), CASE WHEN NULLIF(btrim(d.type_line), '') IS NOT NULL THEN
      jsonb_build_array(jsonb_build_object(
        'faceIndex', 0,
        'name', d.name,
        'characteristicsRef', jsonb_strip_nulls(jsonb_build_object(
          'type_line', d.type_line,
          'mana_cost', d.mana_cost,
          'mana_value', d.mana_value,
          'colors', d.colors,
          'color_identity', d.color_identity
        ))::text
      ))
    ELSE '[]'::jsonb END),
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
$function$;

-- 3. Prefer non-reskin printings when resolving a default printing for a definition.
CREATE OR REPLACE FUNCTION app.read_card_metadata(p_printing_ids uuid[], p_definition_ids uuid[])
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  p_ids uuid[] := COALESCE(p_printing_ids, ARRAY[]::uuid[]);
  d_ids uuid[] := COALESCE(p_definition_ids, ARRAY[]::uuid[]);
  printings_out jsonb;
  definitions_out jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF cardinality(p_ids) > 100 OR cardinality(d_ids) > 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  SELECT COALESCE(jsonb_agg(entry ORDER BY p.id) FILTER (WHERE entry IS NOT NULL), '[]'::jsonb)
  INTO printings_out
  FROM app.printing p
  CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
  WHERE p.id = ANY(p_ids);

  SELECT COALESCE(jsonb_agg(
    first_printing.entry ORDER BY first_printing.definition_id
  ), '[]'::jsonb)
  INTO definitions_out
  FROM (
    SELECT DISTINCT ON (p.definition_id) p.definition_id, entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
    WHERE p.definition_id = ANY(d_ids) AND entry IS NOT NULL
    ORDER BY
      p.definition_id,
      CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
      CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END,
      CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
      CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
      CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
      CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
      s.released_at DESC NULLS LAST,
      p.id ASC
  ) first_printing;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printings', printings_out,
      'definitions', definitions_out
    )
  );
END $function$;

-- 4. Include `flavorName` in `app.read_my_printings` and allow exact lookup by
--    either Oracle name or printing `flavor_name` (plus front-face fallback).
CREATE OR REPLACE FUNCTION app.read_my_printings(
  p_definition uuid,
  p_name text,
  p_set_code text,
  p_collector text,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  result jsonb;
  name_needle text := CASE
    WHEN p_name IS NULL THEN NULL
    ELSE translate(
      lower(btrim(p_name)),
      'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
      'aaaaaaeeeeiiiioooooouuuuyync'
    )
  END;
BEGIN
  IF (p_definition IS NULL) = (p_name IS NULL) OR p_definition = '00000000-0000-0000-0000-000000000000'::uuid
    OR (p_name IS NOT NULL AND length(p_name) NOT BETWEEN 1 AND 1024)
    OR (p_set_code IS NOT NULL AND length(p_set_code) NOT BETWEEN 1 AND 16)
    OR (p_collector IS NOT NULL AND length(p_collector) NOT BETWEEN 1 AND 128)
    OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(page.entry ORDER BY page.id), '[]') INTO result FROM (
    SELECT p.id, jsonb_build_object(
      'id', p.id,
      'definitionId', p.definition_id,
      'externalPrintingRef', p.external_printing_ref,
      'rarity', p.rarity,
      'finish', p.finish,
      'collectorNumber', p.collector_number,
      'language', p.language,
      'flavorName', p.flavor_name,
      'promoTypes', to_jsonb(p.promo_types),
      'frameEffects', to_jsonb(p.frame_effects),
      'borderColor', p.border_color,
      'layout', p.layout,
      'squareCorners', p.square_corners,
      'fullArt', p.full_art,
      'backImageRef', p.back_image_ref,
      'isUniversesBeyond', p.is_universes_beyond,
      'set', jsonb_build_object('id', s.id, 'name', s.name, 'code', s.code)
    ) entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    JOIN app.card_definition d ON d.id = p.definition_id
    WHERE (p_definition IS NULL OR p.definition_id = p_definition)
      AND (
        name_needle IS NULL
        OR translate(
          lower(d.name),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        ) = name_needle
        OR (
          p.flavor_name IS NOT NULL
          AND translate(
            lower(p.flavor_name),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) = name_needle
        )
        OR (
          strpos(d.name, ' // ') > 0
          AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
          AND translate(
            lower(split_part(d.name, ' // ', 1)),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) = name_needle
        )
        OR (
          p.flavor_name IS NOT NULL
          AND strpos(p.flavor_name, ' // ') > 0
          AND lower(split_part(p.flavor_name, ' // ', 1)) <> lower(split_part(p.flavor_name, ' // ', 2))
          AND translate(
            lower(split_part(p.flavor_name, ' // ', 1)),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) = name_needle
        )
        OR (
          p_set_code IS NOT NULL
          AND NOT EXISTS (
            SELECT 1
            FROM app.printing pd
            JOIN app.card_set sd ON sd.id = pd.set_id
            WHERE pd.definition_id = d.id
              AND lower(sd.code) = lower(p_set_code)
              AND (p_collector IS NULL OR pd.collector_number = p_collector)
              AND pd.flavor_name IS NOT NULL
              AND (
                translate(
                  lower(pd.flavor_name),
                  'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
                  'aaaaaaeeeeiiiioooooouuuuyync'
                ) = name_needle
                OR (
                  strpos(pd.flavor_name, ' // ') > 0
                  AND lower(split_part(pd.flavor_name, ' // ', 1)) <> lower(split_part(pd.flavor_name, ' // ', 2))
                  AND translate(
                    lower(split_part(pd.flavor_name, ' // ', 1)),
                    'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
                    'aaaaaaeeeeiiiioooooouuuuyync'
                  ) = name_needle
                )
              )
          )
          AND EXISTS (
            SELECT 1
            FROM app.printing pf
            WHERE pf.definition_id = d.id
              AND pf.flavor_name IS NOT NULL
              AND (
                translate(
                  lower(pf.flavor_name),
                  'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
                  'aaaaaaeeeeiiiioooooouuuuyync'
                ) = name_needle
                OR (
                  strpos(pf.flavor_name, ' // ') > 0
                  AND lower(split_part(pf.flavor_name, ' // ', 1)) <> lower(split_part(pf.flavor_name, ' // ', 2))
                  AND translate(
                    lower(split_part(pf.flavor_name, ' // ', 1)),
                    'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
                    'aaaaaaeeeeiiiioooooouuuuyync'
                  ) = name_needle
                )
              )
          )
        )
      )
      AND (p_set_code IS NULL OR lower(s.code) = lower(p_set_code))
      AND (p_collector IS NULL OR p.collector_number = p_collector)
      AND (p_after IS NULL OR p.id > p_after)
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
      AND lower(COALESCE(p.layout, '')) NOT IN (
        'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
      )
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
    ORDER BY p.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

-- 5. Include `flavorName` in `app.read_my_catalogue`.
CREATE OR REPLACE FUNCTION app.read_my_catalogue(p_definitions uuid[], p_printings uuid[]) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; cards jsonb; printings jsonb;
BEGIN
  IF p_definitions IS NULL OR p_printings IS NULL OR cardinality(p_definitions) > 100 OR cardinality(p_printings) > 100
    OR array_position(p_definitions, NULL) IS NOT NULL OR array_position(p_printings, NULL) IS NOT NULL
    OR '00000000-0000-0000-0000-000000000000'::uuid = ANY(p_definitions)
    OR '00000000-0000-0000-0000-000000000000'::uuid = ANY(p_printings)
    OR cardinality(p_definitions) <> (SELECT count(DISTINCT id) FROM unnest(p_definitions) id)
    OR cardinality(p_printings) <> (SELECT count(DISTINCT id) FROM unnest(p_printings) id) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(to_jsonb(card) ORDER BY card.id), '[]') INTO cards FROM (
    SELECT d.id, d.name, d.oracle_ref AS "oracleRef", d.type_line AS "typeLine"
    FROM app.card_definition d
    WHERE d.id = ANY(p_definitions)
  ) card;
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', p.id,
    'definitionId', p.definition_id,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'collectorNumber', p.collector_number,
    'language', p.language,
    'flavorName', p.flavor_name,
    'promoTypes', to_jsonb(p.promo_types),
    'frameEffects', to_jsonb(p.frame_effects),
    'borderColor', p.border_color,
    'layout', p.layout,
    'squareCorners', p.square_corners,
    'fullArt', p.full_art,
    'backImageRef', p.back_image_ref,
    'isUniversesBeyond', p.is_universes_beyond,
    'set', jsonb_build_object('id', s.id, 'name', s.name, 'code', s.code)
  ) ORDER BY p.id), '[]') INTO printings
  FROM app.printing p
  JOIN app.card_set s ON s.id = p.set_id
  WHERE p.id = ANY(p_printings);
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('cards', cards, 'printings', printings));
END $$;

-- 6. Match printing `flavor_name` in `app.read_my_cards` (both substring and exact fallback).
CREATE OR REPLACE FUNCTION app.read_my_cards(p_query text, p_exact boolean, p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SECURITY INVOKER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  result jsonb;
  needle text := translate(
    lower(btrim(p_query)),
    'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
    'aaaaaaeeeeiiiioooooouuuuyync'
  );
BEGIN
  IF p_query IS NULL OR length(p_query) > 1024 OR p_exact IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
    OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
    SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
    FROM app.card_definition d
    WHERE d.stage2_playable IS DISTINCT FROM false
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
      AND (
        CASE
          WHEN p_exact THEN translate(
            lower(d.name),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) = needle
          WHEN needle = '' THEN true
          ELSE (
            strpos(
              translate(
                lower(d.name),
                'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
                'aaaaaaeeeeiiiioooooouuuuyync'
              ),
              needle
            ) > 0
            OR EXISTS (
              SELECT 1
              FROM app.printing pf
              JOIN app.card_set sf ON sf.id = pf.set_id
              WHERE pf.definition_id = d.id
                AND pf.flavor_name IS NOT NULL
                AND NOT app.is_excluded_non_product_set(sf.code, sf.name)
                AND lower(COALESCE(pf.layout, '')) NOT IN (
                  'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
                )
                AND strpos(
                  translate(
                    lower(pf.flavor_name),
                    'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
                    'aaaaaaeeeeiiiioooooouuuuyync'
                  ),
                  needle
                ) > 0
            )
          )
        END
      )
      AND (p_after IS NULL OR d.id > p_after)
      AND (
        NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
        OR EXISTS (
          SELECT 1
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
        )
      )
    ORDER BY d.id LIMIT p_limit
  ) page;

  -- Front-face fallback for double-faced cards exported without " // Back Face".
  IF p_exact AND needle <> '' AND jsonb_array_length(result) = 0 AND p_after IS NULL THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.card_definition d
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND strpos(d.name, ' // ') > 0
        AND translate(
          lower(split_part(d.name, ' // ', 1)),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        ) = needle
        AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
        AND (
          NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
          OR EXISTS (
            SELECT 1
            FROM app.printing p
            JOIN app.card_set s ON s.id = p.set_id
            WHERE p.definition_id = d.id
              AND NOT app.is_excluded_non_product_set(s.code, s.name)
              AND lower(COALESCE(p.layout, '')) NOT IN (
                'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
              )
          )
        )
      ORDER BY d.id LIMIT p_limit
    ) page;
  END IF;

  -- Exact printing flavor_name fallback (including front-face flavor_name).
  IF p_exact AND needle <> '' AND jsonb_array_length(result) = 0 AND p_after IS NULL THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT DISTINCT ON (d.id) d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.card_definition d
      JOIN app.printing pf ON pf.definition_id = d.id
      JOIN app.card_set sf ON sf.id = pf.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND pf.flavor_name IS NOT NULL
        AND NOT app.is_excluded_non_product_set(sf.code, sf.name)
        AND lower(COALESCE(pf.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (
          translate(
            lower(pf.flavor_name),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) = needle
          OR (
            strpos(pf.flavor_name, ' // ') > 0
            AND lower(split_part(pf.flavor_name, ' // ', 1)) <> lower(split_part(pf.flavor_name, ' // ', 2))
            AND translate(
              lower(split_part(pf.flavor_name, ' // ', 1)),
              'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
              'aaaaaaeeeeiiiioooooouuuuyync'
            ) = needle
          )
        )
      ORDER BY d.id LIMIT p_limit
    ) page;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $function$;

-- 7. Resolve alternate printing names in `app.resolve_my_card_names`, returning
--    the matched `printingId` when a decklist line used a flavor/alternate name.
CREATE OR REPLACE FUNCTION app.resolve_my_card_names(p_names text[]) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  count_in integer;
  result jsonb;
BEGIN
  IF p_names IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  count_in := coalesce(array_length(p_names, 1), 0);
  IF count_in < 1 OR count_in > 200 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF EXISTS (
    SELECT 1 FROM unnest(p_names) AS raw(val)
    WHERE raw.val IS NULL OR length(raw.val) > 1024
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  WITH inputs AS (
    SELECT
      ord,
      raw_name,
      translate(
        lower(btrim(raw_name)),
        'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
        'aaaaaaeeeeiiiioooooouuuuyync'
      ) AS needle
    FROM unnest(p_names) WITH ORDINALITY AS t(raw_name, ord)
  ),
  distinct_needles AS (
    SELECT DISTINCT needle FROM inputs WHERE needle <> ''
  ),
  eligible AS (
    SELECT
      d.id,
      d.name,
      translate(
        lower(d.name),
        'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
        'aaaaaaeeeeiiiioooooouuuuyync'
      ) AS norm_name,
      CASE
        WHEN strpos(d.name, ' // ') > 0
          AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
        THEN translate(
          lower(split_part(d.name, ' // ', 1)),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        )
        ELSE NULL
      END AS norm_front
    FROM app.card_definition d
    WHERE d.stage2_playable IS DISTINCT FROM false
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN (
        'plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem'
      )
      AND (
        translate(
          lower(d.name),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        ) IN (SELECT needle FROM distinct_needles)
        OR (
          strpos(d.name, ' // ') > 0
          AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
          AND translate(
            lower(split_part(d.name, ' // ', 1)),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) IN (SELECT needle FROM distinct_needles)
        )
      )
      AND (
        NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
        OR EXISTS (
          SELECT 1
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
        )
      )
  ),
  exact_hits AS (
    SELECT norm_name AS needle, count(*) AS cnt, min(id::text)::uuid AS first_id
    FROM eligible
    WHERE norm_name IN (SELECT needle FROM distinct_needles)
    GROUP BY norm_name
  ),
  front_hits AS (
    SELECT norm_front AS needle, count(*) AS cnt, min(id::text)::uuid AS first_id
    FROM eligible
    WHERE norm_front IS NOT NULL
      AND norm_front IN (SELECT needle FROM distinct_needles)
    GROUP BY norm_front
  ),
  flavor_candidates AS (
    SELECT
      p.id AS printing_id,
      d.id AS definition_id,
      translate(
        lower(p.flavor_name),
        'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
        'aaaaaaeeeeiiiioooooouuuuyync'
      ) AS norm_flavor,
      CASE
        WHEN strpos(p.flavor_name, ' // ') > 0
          AND lower(split_part(p.flavor_name, ' // ', 1)) <> lower(split_part(p.flavor_name, ' // ', 2))
        THEN translate(
          lower(split_part(p.flavor_name, ' // ', 1)),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        )
        ELSE NULL
      END AS norm_flavor_front,
      CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END AS finish_rank,
      s.released_at
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.flavor_name IS NOT NULL
      AND d.stage2_playable IS DISTINCT FROM false
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
      AND lower(COALESCE(p.layout, '')) NOT IN (
        'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
      )
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN (
        'plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem'
      )
      AND (
        translate(
          lower(p.flavor_name),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        ) IN (SELECT needle FROM distinct_needles)
        OR (
          strpos(p.flavor_name, ' // ') > 0
          AND lower(split_part(p.flavor_name, ' // ', 1)) <> lower(split_part(p.flavor_name, ' // ', 2))
          AND translate(
            lower(split_part(p.flavor_name, ' // ', 1)),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) IN (SELECT needle FROM distinct_needles)
        )
      )
  ),
  flavor_exact_ranked AS (
    SELECT
      norm_flavor AS needle,
      definition_id,
      printing_id,
      row_number() OVER (
        PARTITION BY norm_flavor
        ORDER BY finish_rank ASC, released_at DESC NULLS LAST, printing_id ASC
      ) AS rn
    FROM flavor_candidates
    WHERE norm_flavor IN (SELECT needle FROM distinct_needles)
  ),
  flavor_exact_hits AS (
    SELECT
      needle,
      count(DISTINCT definition_id) AS def_cnt,
      min(definition_id::text)::uuid AS first_def_id,
      max(CASE WHEN rn = 1 THEN printing_id::text END)::uuid AS preferred_printing_id
    FROM flavor_exact_ranked
    GROUP BY needle
  ),
  flavor_front_ranked AS (
    SELECT
      norm_flavor_front AS needle,
      definition_id,
      printing_id,
      row_number() OVER (
        PARTITION BY norm_flavor_front
        ORDER BY finish_rank ASC, released_at DESC NULLS LAST, printing_id ASC
      ) AS rn
    FROM flavor_candidates
    WHERE norm_flavor_front IS NOT NULL
      AND norm_flavor_front IN (SELECT needle FROM distinct_needles)
  ),
  flavor_front_hits AS (
    SELECT
      needle,
      count(DISTINCT definition_id) AS def_cnt,
      min(definition_id::text)::uuid AS first_def_id,
      max(CASE WHEN rn = 1 THEN printing_id::text END)::uuid AS preferred_printing_id
    FROM flavor_front_ranked
    GROUP BY needle
  )
  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'name', i.raw_name,
        'state', CASE
          WHEN i.needle = '' THEN 'missing'
          WHEN eh.cnt = 1 THEN 'resolved'
          WHEN eh.cnt > 1 THEN 'ambiguous'
          WHEN fh.cnt = 1 THEN 'resolved'
          WHEN fh.cnt > 1 THEN 'ambiguous'
          WHEN flh.def_cnt = 1 THEN 'resolved'
          WHEN flh.def_cnt > 1 THEN 'ambiguous'
          WHEN flfh.def_cnt = 1 THEN 'resolved'
          WHEN flfh.def_cnt > 1 THEN 'ambiguous'
          ELSE 'missing'
        END,
        'definitionId', CASE
          WHEN i.needle = '' THEN NULL
          WHEN eh.cnt = 1 THEN eh.first_id
          WHEN eh.cnt IS NULL AND fh.cnt = 1 THEN fh.first_id
          WHEN eh.cnt IS NULL AND fh.cnt IS NULL AND flh.def_cnt = 1 THEN flh.first_def_id
          WHEN eh.cnt IS NULL AND fh.cnt IS NULL AND flh.def_cnt IS NULL AND flfh.def_cnt = 1 THEN flfh.first_def_id
          ELSE NULL
        END,
        'printingId', CASE
          WHEN i.needle = '' THEN NULL
          WHEN eh.cnt IS NOT NULL OR fh.cnt IS NOT NULL THEN NULL
          WHEN flh.def_cnt = 1 THEN flh.preferred_printing_id
          WHEN flh.def_cnt IS NULL AND flfh.def_cnt = 1 THEN flfh.preferred_printing_id
          ELSE NULL
        END
      )
      ORDER BY i.ord
    ),
    '[]'::jsonb
  )
  INTO result
  FROM inputs i
  LEFT JOIN exact_hits eh ON eh.needle = i.needle
  LEFT JOIN front_hits fh ON fh.needle = i.needle
  LEFT JOIN flavor_exact_hits flh ON flh.needle = i.needle
  LEFT JOIN flavor_front_hits flfh ON flfh.needle = i.needle;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', result)
  );
END $$;

REVOKE ALL ON FUNCTION app.resolve_my_card_names(text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_my_card_names(text[]) TO authenticated;

-- 8. Search both canonical Oracle names and printing `flavor_name` in
--    `app.search_cards_rich`, ranking by the stronger match and surfacing the
--    matching flavor printing in `p_unique_cards = true` mode when queried by flavor name.
CREATE OR REPLACE FUNCTION app.search_cards_rich(
  p_query text,
  p_format uuid,
  p_rarity text,
  p_set_id uuid,
  p_after uuid,
  p_limit integer,
  p_unique_cards boolean DEFAULT false
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q_lower text := lower(NULLIF(btrim(COALESCE(p_query, '')), ''));
  unique_cards boolean := COALESCE(p_unique_cards, false);
  after_tier integer;
  after_released date;
  after_set_code text;
  after_price numeric(12,2);
  after_edhrec integer;
  after_name text;
  after_match_rank integer;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  IF p_after IS NOT NULL THEN
    SELECT
      CASE
        WHEN s.released_at IS NOT NULL
          AND s.released_at <= CURRENT_DATE
          AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
          AND COALESCE(s.card_count, 0) >= 80
          AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
        THEN 0
        ELSE 1
      END,
      COALESCE(s.released_at, '1900-01-01'::date),
      lower(COALESCE(s.code, '')),
      COALESCE(p.reference_price_usd, -1::numeric(12,2)),
      COALESCE(d.edhrec_rank, 2147483647),
      lower(d.name),
      CASE
        WHEN q_lower IS NULL THEN 0
        ELSE LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        )
      END
    INTO after_tier, after_released, after_set_code, after_price, after_edhrec, after_name, after_match_rank
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.id = p_after;
  END IF;

  IF q_lower IS NULL THEN
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    scored AS (
      SELECT
        p.id,
        CASE
          WHEN s.released_at IS NOT NULL
            AND s.released_at <= CURRENT_DATE
            AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
            AND COALESCE(s.card_count, 0) >= 80
            AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
          THEN 0
          ELSE 1
        END AS sort_tier,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(COALESCE(s.code, '')) AS sort_set_code,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
    ),
    candidates AS (
      SELECT *
      FROM scored
      WHERE p_after IS NULL
        OR after_tier IS NULL
        OR sort_tier > after_tier
        OR (sort_tier = after_tier AND (
          sort_released < after_released
          OR (sort_released = after_released AND (
            sort_set_code > after_set_code
            OR (sort_set_code = after_set_code AND (
              sort_price < after_price
              OR (sort_price = after_price AND (
                sort_name > after_name
                OR (sort_name = after_name AND id > p_after)
              ))
            ))
          ))
        ))
      ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_tier,
        c.sort_released,
        c.sort_set_code,
        c.sort_price,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  ELSIF unique_cards THEN
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    deduped AS (
      SELECT DISTINCT ON (p.definition_id)
        p.id,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        ) AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (
          strpos(lower(d.name), q_lower) > 0
          OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
        )
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
      ORDER BY
        p.definition_id,
        CASE
          WHEN strpos(lower(d.name), q_lower) = 0
            AND p.flavor_name IS NOT NULL
            AND strpos(lower(p.flavor_name), q_lower) > 0
          THEN 0
          WHEN p.flavor_name IS NULL THEN 0
          ELSE 1
        END,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN lower(d.name) LIKE q_lower || '%' THEN 1
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 2
            ELSE 3
          END,
          CASE
            WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) = q_lower THEN 0
            WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) LIKE q_lower || '%' THEN 1
            WHEN p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0 THEN 2
            ELSE 3
          END
        ) ASC,
        CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
        CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
        CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
        CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
        s.released_at DESC NULLS LAST,
        p.id ASC
    ),
    candidates AS (
      SELECT *
      FROM deduped
      WHERE p_after IS NULL
        OR after_match_rank IS NULL
        OR sort_match_rank > after_match_rank
        OR (sort_match_rank = after_match_rank AND (
          sort_edhrec > after_edhrec
          OR (sort_edhrec = after_edhrec AND (
            sort_name > after_name
            OR (sort_name = after_name AND id > p_after)
          ))
        ))
      ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_match_rank,
        c.sort_edhrec,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  ELSE
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    scored AS (
      SELECT
        p.id,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        ) AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (
          strpos(lower(d.name), q_lower) > 0
          OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
        )
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
    ),
    candidates AS (
      SELECT *
      FROM scored
      WHERE p_after IS NULL
        OR after_match_rank IS NULL
        OR sort_match_rank > after_match_rank
        OR (sort_match_rank = after_match_rank AND (
          sort_edhrec > after_edhrec
          OR (sort_edhrec = after_edhrec AND (
            sort_price < after_price
            OR (sort_price = after_price AND (
              sort_released < after_released
              OR (sort_released = after_released AND (
                sort_name > after_name
                OR (sort_name = after_name AND id > p_after)
              ))
            ))
          ))
        ))
      ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_match_rank,
        c.sort_edhrec,
        c.sort_price,
        c.sort_released,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  END IF;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'printingId')::uuid;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', items, 'nextCursor', cursor_id)
  );
END $$;

-- 9. Match `p.flavor_name` in Marketplace listing search and expose `flavorName`.
CREATE OR REPLACE FUNCTION app.search_market_listings(
  p_search text,
  p_kind text,
  p_rarity text,
  p_min_price numeric,
  p_max_price numeric,
  p_owned boolean,
  p_sort text,
  p_offset integer,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  q text := NULLIF(btrim(COALESCE(p_search, '')), '');
  eff_offset integer := GREATEST(COALESCE(p_offset, 0), 0);
  eff_sort text := COALESCE(NULLIF(p_sort, ''), 'newest');
  items jsonb;
  total_count bigint;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR eff_offset > 10000
     OR eff_sort NOT IN ('newest', 'price_asc', 'price_desc')
     OR (p_kind IS NOT NULL AND p_kind NOT IN ('card', 'pack', 'coin')) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  SELECT count(*) INTO total_count
  FROM app.market_listing l
  JOIN app.asset_definition ad ON ad.id = l.asset_definition_id
  LEFT JOIN app.printing p ON p.id = ad.printing_id
  LEFT JOIN app.card_definition cd ON cd.id = p.definition_id
  LEFT JOIN app.booster_recipe br ON br.id = ad.recipe_id
  LEFT JOIN app.booster_product bp ON bp.id = br.product_id
  WHERE (CASE WHEN COALESCE(p_owned, false) THEN l.seller_id = actor ELSE l.state = 'listed' END)
    AND (p_kind IS NULL OR ad.kind = p_kind)
    AND (p_rarity IS NULL OR p.rarity = p_rarity)
    AND (p_min_price IS NULL OR l.total_price_coins >= p_min_price)
    AND (p_max_price IS NULL OR l.total_price_coins <= p_max_price)
    AND (
      q IS NULL
      OR cd.name ILIKE '%' || q || '%'
      OR (p.flavor_name IS NOT NULL AND p.flavor_name ILIKE '%' || q || '%')
      OR bp.name ILIKE '%' || q || '%'
    );

  WITH filtered AS (
    SELECT
      l.id,
      l.total_price_coins,
      app.market_listing_view(l, actor) || jsonb_build_object(
        'displayName', COALESCE(cd.name, bp.name, ad.currency_key, 'Item'),
        'flavorName', p.flavor_name,
        'rarity', p.rarity,
        'imageUrl', app.printing_art_url(p.image_ref, p.external_printing_ref)
      ) AS view_json
    FROM app.market_listing l
    JOIN app.asset_definition ad ON ad.id = l.asset_definition_id
    LEFT JOIN app.printing p ON p.id = ad.printing_id
    LEFT JOIN app.card_definition cd ON cd.id = p.definition_id
    LEFT JOIN app.booster_recipe br ON br.id = ad.recipe_id
    LEFT JOIN app.booster_product bp ON bp.id = br.product_id
    WHERE (CASE WHEN COALESCE(p_owned, false) THEN l.seller_id = actor ELSE l.state = 'listed' END)
      AND (p_kind IS NULL OR ad.kind = p_kind)
      AND (p_rarity IS NULL OR p.rarity = p_rarity)
      AND (p_min_price IS NULL OR l.total_price_coins >= p_min_price)
      AND (p_max_price IS NULL OR l.total_price_coins <= p_max_price)
      AND (
        q IS NULL
        OR cd.name ILIKE '%' || q || '%'
        OR (p.flavor_name IS NOT NULL AND p.flavor_name ILIKE '%' || q || '%')
        OR bp.name ILIKE '%' || q || '%'
      )
    ORDER BY
      CASE WHEN eff_sort = 'price_asc' THEN l.total_price_coins END ASC,
      CASE WHEN eff_sort = 'price_desc' THEN l.total_price_coins END DESC,
      l.id DESC
    OFFSET eff_offset
    LIMIT p_limit
  )
  SELECT COALESCE(jsonb_agg(view_json), '[]'::jsonb) INTO items FROM filtered;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'offset', eff_offset,
      'total', total_count,
      'items', items
    )
  );
END $$;

COMMIT;
