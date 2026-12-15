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
ROLLBACK;
