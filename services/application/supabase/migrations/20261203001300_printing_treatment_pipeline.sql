-- Phase 1: Plumb exact printing treatment metadata (promo_types, frame_effects,
-- border_color, layout, square_corners, back_image_ref, is_universes_beyond)
-- through catalogue ingestion, publication, and authenticated catalogue reads.

ALTER TABLE app.printing
  ADD COLUMN IF NOT EXISTS frame_effects text[] NOT NULL DEFAULT ARRAY[]::text[];

GRANT SELECT (frame_effects, promo_types, border_color, layout, square_corners, back_image_ref)
  ON app.printing TO authenticated;

CREATE OR REPLACE FUNCTION app.validate_catalogue_metadata(p_record jsonb) RETURNS void
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  key text;
  identity uuid;
  finishes jsonb;
BEGIN
  IF jsonb_typeof(p_record) IS DISTINCT FROM 'object'
    OR NOT p_record ?& ARRAY['externalPrintingRef','oracleRef','name','set','collectorNumber','language','rarity','finishes','layout','faceNames']
    OR p_record - ARRAY[
      'externalPrintingRef','oracleRef','name','set','collectorNumber','language','rarity',
      'finishes','layout','faceNames','gameChanger','isUniversesBeyond',
      'promoTypes','frameEffects','borderColor','squareCorners','backImageRef'
    ] <> '{}'
    OR (p_record ? 'gameChanger' AND jsonb_typeof(p_record->'gameChanger') IS DISTINCT FROM 'boolean')
    OR (p_record ? 'isUniversesBeyond' AND jsonb_typeof(p_record->'isUniversesBeyond') IS DISTINCT FROM 'boolean')
    OR (p_record ? 'squareCorners' AND jsonb_typeof(p_record->'squareCorners') IS DISTINCT FROM 'boolean')
    OR (p_record ? 'borderColor' AND p_record->'borderColor' <> 'null'::jsonb AND (
      jsonb_typeof(p_record->'borderColor') IS DISTINCT FROM 'string'
      OR length(p_record->>'borderColor') NOT BETWEEN 1 AND 32
    ))
    OR (p_record ? 'backImageRef' AND p_record->'backImageRef' <> 'null'::jsonb AND (
      jsonb_typeof(p_record->'backImageRef') IS DISTINCT FROM 'string'
      OR NOT coalesce(p_record->>'backImageRef' ~ '^[!-~]{1,128}$', false)
    ))
    OR (p_record ? 'promoTypes' AND (
      jsonb_typeof(p_record->'promoTypes') IS DISTINCT FROM 'array'
      OR EXISTS(SELECT 1 FROM jsonb_array_elements(p_record->'promoTypes') t WHERE jsonb_typeof(t) <> 'string' OR length(t#>>'{}') NOT BETWEEN 1 AND 64)
    ))
    OR (p_record ? 'frameEffects' AND (
      jsonb_typeof(p_record->'frameEffects') IS DISTINCT FROM 'array'
      OR EXISTS(SELECT 1 FROM jsonb_array_elements(p_record->'frameEffects') t WHERE jsonb_typeof(t) <> 'string' OR length(t#>>'{}') NOT BETWEEN 1 AND 64)
    ))
    OR jsonb_typeof(p_record->'set') IS DISTINCT FROM 'object'
    OR NOT (p_record->'set') ?& ARRAY['externalRef','name','code']
    OR (p_record->'set') - ARRAY['externalRef','name','code'] <> '{}' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid catalogue metadata shape';
  END IF;
  FOREACH key IN ARRAY ARRAY['externalPrintingRef','oracleRef'] LOOP
    identity := (p_record->>key)::uuid;
    IF identity IS NULL OR identity = '00000000-0000-0000-0000-000000000000'::uuid OR identity::text <> p_record->>key THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'canonical catalogue identity required';
    END IF;
  END LOOP;
  identity := (p_record->'set'->>'externalRef')::uuid;
  IF identity IS NULL OR identity = '00000000-0000-0000-0000-000000000000'::uuid OR identity::text <> p_record->'set'->>'externalRef'
    OR jsonb_typeof(p_record->'name') IS DISTINCT FROM 'string' OR length(p_record->>'name') NOT BETWEEN 1 AND 1024
    OR jsonb_typeof(p_record->'collectorNumber') IS DISTINCT FROM 'string' OR length(p_record->>'collectorNumber') NOT BETWEEN 1 AND 128
    OR jsonb_typeof(p_record->'language') IS DISTINCT FROM 'string' OR NOT coalesce(p_record->>'language' ~ '^[A-Za-z0-9_-]{1,16}$', false)
    OR jsonb_typeof(p_record->'rarity') IS DISTINCT FROM 'string' OR NOT coalesce(p_record->>'rarity' ~ '^[!-~]{1,64}$', false)
    OR jsonb_typeof(p_record->'layout') IS DISTINCT FROM 'string' OR length(p_record->>'layout') NOT BETWEEN 1 AND 64
    OR jsonb_typeof(p_record->'set'->'name') IS DISTINCT FROM 'string' OR length(p_record->'set'->>'name') NOT BETWEEN 1 AND 1024
    OR jsonb_typeof(p_record->'set'->'code') IS DISTINCT FROM 'string' OR NOT coalesce(p_record->'set'->>'code' ~ '^[A-Za-z0-9]{1,16}$', false)
    OR jsonb_typeof(p_record->'faceNames') IS DISTINCT FROM 'array' OR jsonb_array_length(p_record->'faceNames') NOT BETWEEN 1 AND 16
    OR EXISTS(SELECT 1 FROM jsonb_array_elements(p_record->'faceNames') face WHERE jsonb_typeof(face) <> 'string' OR length(face#>>'{}') NOT BETWEEN 1 AND 1024) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid catalogue labels or identity';
  END IF;
  finishes := p_record->'finishes';
  IF jsonb_typeof(finishes) IS DISTINCT FROM 'array' OR jsonb_array_length(finishes) NOT BETWEEN 1 AND 3
    OR EXISTS(SELECT 1 FROM jsonb_array_elements(finishes) finish WHERE jsonb_typeof(finish) <> 'string' OR finish#>>'{}' NOT IN ('nonfoil','foil','etched'))
    OR (SELECT count(DISTINCT finish) FROM jsonb_array_elements(finishes) finish) <> jsonb_array_length(finishes) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'distinct supported source finishes required';
  END IF;
END $$;

CREATE OR REPLACE FUNCTION app.finish_catalogue_publication(p_publication uuid) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET statement_timeout = '55s' AS $$
DECLARE
  publication app.command_receipt;
  terms jsonb;
  total bigint;
  printings bigint;
  definitions bigint;
  sets bigint;
  unpublished uuid[];
  commander_subset boolean;
BEGIN
  PERFORM pg_advisory_xact_lock(hashtextextended('spellwake:catalogue-publication', 0));
  SELECT * INTO STRICT publication
  FROM app.command_receipt
  WHERE id = p_publication
    AND principal_key = 'cataloguer:scryfall-metadata-v1'
    AND scope = 'catalogue_source'
  FOR UPDATE;
  IF publication.state = 'accepted' THEN RETURN publication.id; END IF;
  IF publication.state <> 'pending' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue publication cannot finish';
  END IF;
  terms := publication.result_ref::jsonb;
  commander_subset := publication.request_ref = 'sha256:212faafc74b0c9305381f00c91021d089e9d17a602ea86f14890e4610ad4062c:scryfall-catalogue-metadata-v1:commander-pilot:sha256:0a48b1be271b981739d4a0858ab61c54fce785d3868591acaab20801a0a79feb';
  IF (SELECT count(*) FROM app.command_receipt
      WHERE principal_key = 'cataloguer:scryfall-metadata-v1'
        AND scope = 'catalogue_batch'
        AND target_ref = p_publication::text
        AND state = 'accepted') <> (terms->>'batchCount')::bigint THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue batches are incomplete';
  END IF;

  DROP TABLE IF EXISTS pg_temp.spellwake_catalogue_release_records;
  CREATE TEMP TABLE spellwake_catalogue_release_records ON COMMIT DROP AS
  SELECT r.definition_id, item metadata
  FROM app.card_definition_revision r
  CROSS JOIN jsonb_array_elements(r.source_metadata->'records') item
  WHERE r.catalogue_receipt_id = p_publication;
  CREATE UNIQUE INDEX ON spellwake_catalogue_release_records((metadata->>'externalPrintingRef'));

  SELECT count(*), coalesce(sum(jsonb_array_length(metadata->'finishes')), 0),
         count(DISTINCT definition_id), count(DISTINCT metadata->'set'->>'externalRef')
  INTO total, printings, definitions, sets
  FROM pg_temp.spellwake_catalogue_release_records;
  IF total <> (terms->>'supportedRecords')::bigint
    OR printings <> (terms->>'printingCount')::bigint
    OR definitions <> (terms->>'definitionCount')::bigint
    OR sets <> (terms->>'setCount')::bigint
    OR EXISTS(SELECT 1 FROM pg_temp.spellwake_catalogue_release_records
              GROUP BY metadata->'set'->>'externalRef'
              HAVING count(DISTINCT metadata->'set') <> 1) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue projection coverage or set identity differs';
  END IF;

  IF commander_subset THEN
    IF EXISTS(SELECT 1 FROM app.card_definition d JOIN app.command_receipt prior ON prior.id = d.catalogue_receipt_id
              JOIN app.card_definition_revision staged ON staged.definition_id = d.id AND staged.catalogue_receipt_id = p_publication
              WHERE prior.state = 'accepted')
      OR EXISTS(SELECT 1 FROM app.card_set s JOIN app.command_receipt prior ON prior.id = s.catalogue_receipt_id
                JOIN pg_temp.spellwake_catalogue_release_records record ON record.metadata->'set'->>'externalRef' = s.external_set_ref
                WHERE prior.state = 'accepted' AND (s.name, s.code) IS DISTINCT FROM (record.metadata->'set'->>'name', record.metadata->'set'->>'code'))
      OR EXISTS(SELECT 1 FROM pg_temp.spellwake_catalogue_release_records record
                JOIN app.printing p ON p.external_printing_ref = record.metadata->>'externalPrintingRef'
                JOIN app.command_receipt prior ON prior.id = p.catalogue_receipt_id
                WHERE prior.state = 'accepted' AND (p.rarity, p.collector_number, p.language) IS DISTINCT FROM (record.metadata->>'rarity', record.metadata->>'collectorNumber', record.metadata->>'language')) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'Commander catalogue subset conflicts with accepted metadata';
    END IF;
  ELSIF EXISTS(SELECT 1 FROM app.card_definition d JOIN app.command_receipt prior ON prior.id = d.catalogue_receipt_id
               JOIN app.card_definition_revision staged ON staged.definition_id = d.id AND staged.catalogue_receipt_id = p_publication
               WHERE prior.state = 'accepted' AND (prior.result_ref::jsonb->>'sourceUpdatedAt')::timestamptz >= (terms->>'sourceUpdatedAt')::timestamptz)
    OR EXISTS(SELECT 1 FROM app.card_set s JOIN app.command_receipt prior ON prior.id = s.catalogue_receipt_id
              JOIN pg_temp.spellwake_catalogue_release_records record ON record.metadata->'set'->>'externalRef' = s.external_set_ref
              WHERE prior.state = 'accepted' AND (prior.result_ref::jsonb->>'sourceUpdatedAt')::timestamptz >= (terms->>'sourceUpdatedAt')::timestamptz) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue source does not advance current metadata';
  END IF;

  IF (SELECT count(*) FROM pg_temp.spellwake_catalogue_release_records record
      CROSS JOIN jsonb_array_elements(record.metadata->'finishes') finishes(value)
      JOIN app.printing p ON p.external_printing_ref = record.metadata->>'externalPrintingRef'
                         AND p.finish = (finishes.value#>>'{}')
                         AND p.definition_id = record.definition_id
      JOIN app.card_set s ON s.id = p.set_id
                         AND s.external_set_ref = record.metadata->'set'->>'externalRef') <> printings THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'materialized catalogue identities are incomplete';
  END IF;

  SELECT coalesce(array_agg(id), '{}') INTO unpublished
  FROM app.command_receipt
  WHERE principal_key = 'cataloguer:scryfall-metadata-v1'
    AND scope = 'catalogue_source'
    AND state = 'pending'
    AND id <> p_publication;

  UPDATE app.card_set s
  SET name = source.metadata->>'name',
      code = source.metadata->>'code',
      catalogue_receipt_id = p_publication
  FROM (SELECT DISTINCT metadata->'set' metadata FROM pg_temp.spellwake_catalogue_release_records) source
  WHERE s.external_set_ref = source.metadata->>'externalRef'
    AND ((s.name, s.code) IS DISTINCT FROM (source.metadata->>'name', source.metadata->>'code')
         OR s.catalogue_receipt_id IS NULL
         OR s.catalogue_receipt_id = ANY(unpublished));

  UPDATE app.printing p
  SET rarity = record.metadata->>'rarity',
      collector_number = record.metadata->>'collectorNumber',
      language = record.metadata->>'language',
      is_universes_beyond = coalesce((record.metadata->>'isUniversesBeyond')::boolean, false),
      promo_types = coalesce(
        (SELECT array_agg(v) FROM jsonb_array_elements_text(coalesce(record.metadata->'promoTypes', '[]'::jsonb)) v),
        ARRAY[]::text[]
      ),
      frame_effects = coalesce(
        (SELECT array_agg(v) FROM jsonb_array_elements_text(coalesce(record.metadata->'frameEffects', '[]'::jsonb)) v),
        ARRAY[]::text[]
      ),
      border_color = coalesce(record.metadata->>'borderColor', p.border_color),
      layout = record.metadata->>'layout',
      square_corners = coalesce((record.metadata->>'squareCorners')::boolean, false),
      back_image_ref = coalesce(record.metadata->>'backImageRef', p.back_image_ref),
      catalogue_receipt_id = p_publication
  FROM pg_temp.spellwake_catalogue_release_records record
  CROSS JOIN jsonb_array_elements(record.metadata->'finishes') finishes(value)
  WHERE p.external_printing_ref = record.metadata->>'externalPrintingRef'
    AND p.finish = (finishes.value#>>'{}')
    AND ((p.rarity, p.collector_number, p.language, p.is_universes_beyond, p.promo_types, p.frame_effects, p.border_color, p.layout, p.square_corners, p.back_image_ref)
           IS DISTINCT FROM (
             record.metadata->>'rarity',
             record.metadata->>'collectorNumber',
             record.metadata->>'language',
             coalesce((record.metadata->>'isUniversesBeyond')::boolean, false),
             coalesce((SELECT array_agg(v) FROM jsonb_array_elements_text(coalesce(record.metadata->'promoTypes', '[]'::jsonb)) v), ARRAY[]::text[]),
             coalesce((SELECT array_agg(v) FROM jsonb_array_elements_text(coalesce(record.metadata->'frameEffects', '[]'::jsonb)) v), ARRAY[]::text[]),
             coalesce(record.metadata->>'borderColor', p.border_color),
             record.metadata->>'layout',
             coalesce((record.metadata->>'squareCorners')::boolean, false),
             coalesce(record.metadata->>'backImageRef', p.back_image_ref)
           )
         OR p.catalogue_receipt_id IS NULL
         OR p.catalogue_receipt_id = ANY(unpublished));

  UPDATE app.card_definition d
  SET name = r.source_metadata->'common'->>'name',
      is_game_changer = agg.any_game_changer,
      ub_only_oracle = agg.all_ub,
      catalogue_receipt_id = p_publication
  FROM app.card_definition_revision r
  JOIN (
    SELECT definition_id,
           bool_or(coalesce((metadata->>'gameChanger')::boolean, false)) AS any_game_changer,
           bool_and(coalesce((metadata->>'isUniversesBeyond')::boolean, false)) AS all_ub
    FROM pg_temp.spellwake_catalogue_release_records
    GROUP BY definition_id
  ) agg ON agg.definition_id = r.definition_id
  WHERE r.definition_id = d.id AND r.catalogue_receipt_id = p_publication;

  INSERT INTO app.card_face(definition_revision_id, face_index, name, characteristics_ref)
  SELECT r.id, ordinality - 1, face#>>'{}', r.rules_text_ref || '#face=' || (ordinality - 1)::text
  FROM app.card_definition_revision r
  CROSS JOIN jsonb_array_elements(r.source_metadata->'common'->'faceNames') WITH ORDINALITY faces(face, ordinality)
  WHERE r.catalogue_receipt_id = p_publication;

  UPDATE app.command_receipt
  SET state = 'accepted',
      response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', p_publication))
  WHERE id = p_publication;

  DROP TABLE pg_temp.spellwake_catalogue_release_records;
  RETURN p_publication;
END $$;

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
    'backImageRef', p.back_image_ref,
    'isUniversesBeyond', p.is_universes_beyond,
    'set', jsonb_build_object('id', s.id, 'name', s.name, 'code', s.code)
  ) ORDER BY p.id), '[]') INTO printings
  FROM app.printing p
  JOIN app.card_set s ON s.id = p.set_id
  WHERE p.id = ANY(p_printings);
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('cards', cards, 'printings', printings));
END $$;
