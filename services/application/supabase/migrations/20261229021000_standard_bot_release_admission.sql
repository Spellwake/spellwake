BEGIN;
SET LOCAL lock_timeout = '3s';

-- The database and the native catalogue refresh independently. Keep the
-- engine's Standard decisions with its immutable release, including empty
-- sets. A missing row identifies legacy manifests without these decisions.
CREATE TABLE IF NOT EXISTS app.release_standard_admission (
  release_id uuid PRIMARY KEY REFERENCES app.qualified_release(id),
  definition_ids uuid[] NOT NULL CHECK (array_position(definition_ids, NULL) IS NULL)
);
ALTER TABLE app.release_standard_admission ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.release_standard_admission FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.release_standard_admission FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Preserve the publication RPC's byte-for-byte evidence and existing
-- grants. The preceding insert already bound each Oracle to its revision.
DO $publish$
DECLARE
  src text := replace(pg_get_functiondef(
    'app.register_dynamic_constructed_release(uuid,text,text,text,text,text)'::regprocedure
  ), chr(13), '');
  marker text := 'ANALYZE app.release_card_program (release_id);';
BEGIN
  IF position('INSERT INTO app.release_standard_admission' IN src) > 0 THEN RETURN; END IF;
  IF cardinality(string_to_array(src, marker)) <> 2 THEN
    RAISE EXCEPTION 'Unknown Constructed release registration';
  END IF;
  EXECUTE replace(src, marker, $membership$
  IF (candidate->'cards'->0) ? 'standardLegal' THEN
    INSERT INTO app.release_standard_admission(release_id, definition_ids)
    SELECT successor, coalesce(array_agg(r.definition_id ORDER BY r.definition_id)
      FILTER (WHERE c->'standardLegal' = 'true'::jsonb), ARRAY[]::uuid[])
    FROM jsonb_array_elements(candidate->'cards') c
    JOIN app.card_definition_revision r ON r.id = (c->>'definitionRevisionId')::uuid
    HAVING count(*) FILTER (WHERE jsonb_typeof(c->'standardLegal') = 'boolean') = expected_cards;
    IF NOT FOUND THEN RAISE EXCEPTION 'Incomplete Standard admission'; END IF;
  END IF;
  $membership$ || marker);
END
$publish$;

-- Read once per draw. Keep all prior tier, format, printing, current ban
-- list and program checks. Exclusions are preferences, so enforce the
-- release constraint in the hard eligibility check instead.
DO $draw$
DECLARE
  src text := replace(pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure), chr(13), '');
  decl text := 'chosen record;';
  draw text := 'FOR chosen IN';
  gate text := 'c.stage2_playable IS FALSE';
BEGIN
  IF position('FROM app.release_standard_admission' IN src) > 0 THEN RETURN; END IF;
  IF cardinality(string_to_array(src, decl)) <> 2
    OR cardinality(string_to_array(src, draw)) <> 2
    OR cardinality(string_to_array(src, gate)) <> 2 THEN
    RAISE EXCEPTION 'Unknown AI pool qualification';
  END IF;
  src := replace(src, decl, decl || E'\n  standard_ids uuid[];');
  src := replace(src, draw, $membership$
  IF fmt_key = 'standard' AND req_release IS NOT NULL THEN
    SELECT a.definition_ids INTO standard_ids
    FROM app.release_standard_admission a WHERE a.release_id = req_release;
  END IF;
  $membership$ || draw);
  EXECUTE replace(src, gate, gate || $gate$
          OR (standard_ids IS NOT NULL AND de.section <> 'considering'
              AND de.definition_id <> ALL(standard_ids))$gate$);
END
$draw$;
COMMIT;
