-- A visible definition can have a revision without any individual face records.
BEGIN;
DO $test$
DECLARE
  definition uuid;
  revision uuid;
  card_set_id uuid;
  printing uuid;
  faces jsonb;
BEGIN
  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_cost, mana_value, colors, color_identity)
  VALUES (gen_random_uuid()::text, 'Spined Wurm', 'Creature — Wurm', '{4}{G}', 5, ARRAY['G'], ARRAY['G'])
  RETURNING id INTO definition;
  INSERT INTO app.card_definition_revision(definition_id, revision_ref, rules_text_ref)
  VALUES (definition, 'fixture', 'fixture:rules') RETURNING id INTO revision;
  INSERT INTO app.card_set(external_set_ref, name)
  VALUES (gen_random_uuid()::text, 'Fixture') RETURNING id INTO card_set_id;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (definition, card_set_id, gen_random_uuid()::text, 'common', 'nonfoil')
  RETURNING id INTO printing;

  faces := app.card_printing_rich_json(printing)->'faces';
  IF jsonb_array_length(faces) IS DISTINCT FROM 1
     OR faces #> '{0,faceIndex}' IS DISTINCT FROM '0'::jsonb
     OR faces #>> '{0,name}' IS DISTINCT FROM 'Spined Wurm'
     OR (faces #>> '{0,characteristicsRef}')::jsonb IS DISTINCT FROM
       '{"type_line":"Creature — Wurm","mana_cost":"{4}{G}","mana_value":5,"colors":["G"],"color_identity":["G"]}'::jsonb THEN
    RAISE EXCEPTION 'Missing definition characteristics: %', faces;
  END IF;

  -- Stored faces take precedence, including their order and face-specific costs.
  INSERT INTO app.card_face(definition_revision_id, face_index, name, characteristics_ref)
  VALUES (revision, 1, 'Back', 'opaque:back'),
         (revision, 0, 'Front', '{"type_line":"Instant","mana_cost":"{U}"}');
  faces := app.card_printing_rich_json(printing)->'faces';
  IF jsonb_array_length(faces) IS DISTINCT FROM 2
     OR (faces #>> '{0,characteristicsRef}')::jsonb IS DISTINCT FROM '{"type_line":"Instant","mana_cost":"{U}"}'::jsonb
     OR faces #>> '{1,characteristicsRef}' IS DISTINCT FROM 'opaque:back' THEN
    RAISE EXCEPTION 'Stored faces changed: %', faces;
  END IF;
END
$test$;

-- Exercise the same two batches used by the dynamic catalogue import.
DO $sync$
DECLARE
  oracle text := 'scryfall:oracle:' || gen_random_uuid()::text;
  print_ref text := 'scryfall:' || gen_random_uuid()::text;
  set_code text := left(md5(oracle), 12);
  item jsonb := jsonb_build_object(
    'oracleRef', oracle, 'name', 'Catalogue fixture', 'typeLine', 'Creature — Wurm',
    'manaCost', '{4}{G}', 'manaValue', 5, 'colors', ARRAY['G'], 'colorIdentity', ARRAY['G']
  );
  printing uuid;
  revision uuid;
  stored jsonb;
BEGIN
  IF has_function_privilege('anon', 'app.sync_dynamic_card_faces(uuid[])', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.sync_dynamic_card_faces(uuid[])', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.sync_dynamic_card_faces(uuid[])', 'EXECUTE') THEN
    RAISE EXCEPTION 'Face sync must only run inside the catalogue import';
  END IF;
  INSERT INTO app.card_set(external_set_ref, name, code)
  VALUES (gen_random_uuid()::text, 'Catalogue fixture', set_code);

  PERFORM app.upsert_dynamic_catalogue_cards(jsonb_build_array(item), '[]');
  PERFORM app.upsert_dynamic_catalogue_cards('[]', jsonb_build_array(jsonb_build_object(
    'oracleRef', oracle, 'externalPrintingRef', print_ref, 'setCode', set_code,
    'rarity', 'common', 'finish', 'nonfoil'
  )));
  SELECT p.id, r.id INTO STRICT printing, revision
  FROM app.printing p JOIN app.card_definition_revision r ON r.definition_id = p.definition_id
  WHERE p.external_printing_ref = print_ref;
  SELECT characteristics_ref::jsonb INTO STRICT stored FROM app.card_face
  WHERE definition_revision_id = revision AND face_index = 0;
  IF stored->>'type_line' IS DISTINCT FROM 'Creature — Wurm' OR stored->>'mana_cost' IS DISTINCT FROM '{4}{G}' THEN
    RAISE EXCEPTION 'New dynamic card has incomplete face metadata: %', stored;
  END IF;

  item := item || '{"typeLine":"Artifact Creature — Wurm","manaCost":"{5}{U}","manaValue":6,"colors":["U"],"colorIdentity":["U"]}';
  PERFORM app.upsert_dynamic_catalogue_cards(jsonb_build_array(item), '[]');
  PERFORM app.upsert_dynamic_catalogue_cards(jsonb_build_array(item), '[]');
  SELECT characteristics_ref::jsonb INTO STRICT stored FROM app.card_face
  WHERE definition_revision_id = revision;
  IF NOT stored @> '{"type_line":"Artifact Creature — Wurm","mana_cost":"{5}{U}","mana_value":6,"colors":["U"],"color_identity":["U"]}'
     OR (app.card_printing_rich_json(printing) #>> '{faces,0,characteristicsRef}')::jsonb IS DISTINCT FROM stored THEN
    RAISE EXCEPTION 'Repeated sync produced stale metadata: %', stored;
  END IF;

  UPDATE app.card_face SET characteristics_ref = '{"type_line":"Instant","mana_cost":"{5}{U}","artist":"Fixture"}'
  WHERE definition_revision_id = revision;
  PERFORM app.upsert_dynamic_catalogue_cards(jsonb_build_array(item), '[]');
  SELECT characteristics_ref::jsonb INTO STRICT stored FROM app.card_face
  WHERE definition_revision_id = revision;
  IF stored->>'type_line' IS DISTINCT FROM 'Instant' OR stored->>'artist' IS DISTINCT FROM 'Fixture' THEN
    RAISE EXCEPTION 'Sync replaced an independent face: %', stored;
  END IF;
END
$sync$;
ROLLBACK;
