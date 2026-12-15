BEGIN;

-- Only maintain faces made from dynamic definitions. A published revision or
-- a face with its own characteristics must keep its original source data.
CREATE OR REPLACE FUNCTION app.sync_dynamic_card_faces(p_definition_ids uuid[])
RETURNS void
LANGUAGE sql SET search_path = '' AS $$
  WITH derived AS (
    SELECT r.id AS revision_id, d.name,
      jsonb_strip_nulls(jsonb_build_object(
        'from_definition', true,
        'type_line', d.type_line,
        'mana_cost', d.mana_cost,
        'mana_value', d.mana_value,
        'colors', d.colors,
        'color_identity', d.color_identity
      ))::text AS characteristics_ref
    FROM app.card_definition d
    JOIN app.card_definition_revision r ON r.definition_id = d.id
    WHERE d.id = ANY(p_definition_ids)
      AND d.catalogue_receipt_id IS NULL
      AND r.catalogue_receipt_id IS NULL
      AND r.revision_ref = 'oracle:v1'
      AND NULLIF(btrim(d.type_line), '') IS NOT NULL
      AND NOT EXISTS (
        SELECT 1 FROM app.card_face f
        WHERE f.definition_revision_id = r.id AND f.face_index <> 0
      )
  ), refreshed AS (
    UPDATE app.card_face f
    SET name = d.name, characteristics_ref = d.characteristics_ref
    FROM derived d
    WHERE f.definition_revision_id = d.revision_id AND f.face_index = 0
      AND CASE WHEN f.characteristics_ref LIKE '{%"from_definition"%'
        THEN f.characteristics_ref::jsonb @> '{"from_definition":true}'::jsonb
        ELSE false END
      AND (f.name, f.characteristics_ref) IS DISTINCT FROM (d.name, d.characteristics_ref)
  )
  INSERT INTO app.card_face (definition_revision_id, face_index, name, characteristics_ref)
  SELECT d.revision_id, 0, d.name, d.characteristics_ref
  FROM derived d
  WHERE NOT EXISTS (SELECT 1 FROM app.card_face f WHERE f.definition_revision_id = d.revision_id)
  ON CONFLICT (definition_revision_id, face_index) DO NOTHING
$$;
REVOKE ALL ON FUNCTION app.sync_dynamic_card_faces(uuid[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- A second statement sees revisions inserted by the data-modifying CTE.
-- Preserve the existing bulk import and its service-only permissions.
DO $patch$
DECLARE
  src text := pg_get_functiondef('app.upsert_dynamic_catalogue_cards(jsonb,jsonb)'::regprocedure);
  declaration text := 'defs_upserted integer := 0;';
  count_query text := 'SELECT count(*) INTO defs_upserted FROM upserted;';
BEGIN
  IF strpos(src, 'app.sync_dynamic_card_faces(') > 0 THEN RETURN; END IF;
  IF strpos(src, declaration) = 0 OR strpos(src, count_query) = 0
     OR strpos(src, 'ensured_revisions AS (') = 0 THEN
    RAISE EXCEPTION 'Unexpected dynamic catalogue import structure';
  END IF;
  src := replace(src, declaration, declaration || E'\n  definition_ids uuid[];');
  src := replace(src, count_query,
    E'SELECT count(*), array_agg(id) INTO defs_upserted, definition_ids FROM upserted;\n' ||
    '    PERFORM app.sync_dynamic_card_faces(definition_ids);');
  EXECUTE src;
END
$patch$;

SELECT app.sync_dynamic_card_faces(ARRAY(
  SELECT r.definition_id
  FROM app.card_definition_revision r
  WHERE r.revision_ref = 'oracle:v1' AND r.catalogue_receipt_id IS NULL
    AND NOT EXISTS (SELECT 1 FROM app.card_face f WHERE f.definition_revision_id = r.id)
));

COMMIT;
