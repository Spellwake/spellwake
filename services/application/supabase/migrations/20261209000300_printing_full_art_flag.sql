-- Persist Scryfall's `full_art` boolean on `app.printing` and expose `fullArt`
-- through `app.read_my_printings` and `app.read_my_catalogue`.

BEGIN;

ALTER TABLE app.printing
  ADD COLUMN IF NOT EXISTS full_art boolean NOT NULL DEFAULT false;

-- Immediately backfill any printing whose frame_effects already includes 'fullart'.
UPDATE app.printing
SET full_art = true
WHERE NOT full_art
  AND frame_effects @> ARRAY['fullart'];

CREATE OR REPLACE FUNCTION app.read_my_printings(
  p_definition uuid,
  p_name text,
  p_set_code text,
  p_collector text,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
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
      AND (p_name IS NULL OR lower(d.name) = lower(btrim(p_name)))
      AND (p_set_code IS NULL OR lower(s.code) = lower(p_set_code))
      AND (p_collector IS NULL OR p.collector_number = p_collector)
      AND (p_after IS NULL OR p.id > p_after)
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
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
    SELECT d.id, d.name, d.oracle_ref AS "oracleRef" FROM app.card_definition d WHERE d.id = ANY(p_definitions)
  ) card;
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', p.id,
    'definitionId', p.definition_id,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'collectorNumber', p.collector_number,
    'language', p.language,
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

COMMIT;
