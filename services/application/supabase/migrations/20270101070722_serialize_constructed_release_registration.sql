BEGIN;

CREATE OR REPLACE FUNCTION app.register_dynamic_constructed_release(
  p_parent uuid,
  p_evidence text,
  p_kernel text,
  p_rules text,
  p_source text,
  p_manifest text
)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
SET statement_timeout TO '120s'
AS $fn$
DECLARE
  candidate jsonb;
  successor uuid;
  evidence text;
  expected_cards integer;
  inserted_cards integer;
BEGIN
  IF p_manifest IS NULL OR octet_length(p_manifest) NOT BETWEEN 1 AND 16777216
    OR NOT coalesce(
      p_kernel ~ '^sha256:[0-9a-f]{64}$'
      AND p_rules ~ '^sha256:[0-9a-f]{64}$'
      AND p_source ~ '^sha256:[0-9a-f]{64}$',
      false
    )
  THEN
    RAISE EXCEPTION 'Invalid Constructed release inputs';
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.qualified_release
    WHERE id = p_parent AND evidence_ref = p_evidence
  ) THEN
    RAISE EXCEPTION 'Parent Constructed release mismatch';
  END IF;

  candidate := p_manifest::jsonb;
  successor := (candidate->>'releaseId')::uuid;
  evidence := 'sha256:' || encode(sha256(convert_to(p_manifest, 'UTF8')), 'hex');

  IF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-constructed-v2'
    OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'array'
  THEN
    RAISE EXCEPTION 'Invalid Constructed manifest schema';
  END IF;

  -- A waiter must see the first writer's committed successor before inserting.
  PERFORM pg_advisory_xact_lock(hashtextextended('constructed-refresh:' || p_parent::text, 0));

  IF EXISTS (
    SELECT 1 FROM app.qualified_release q
    WHERE q.id = successor
      AND q.kernel_ref = p_kernel
      AND q.rules_ref = p_rules
      AND q.program_manifest_ref = p_source
      AND q.evidence_ref = evidence
  ) THEN
    RETURN evidence;
  END IF;

  INSERT INTO app.qualified_release(
    id, release_ref, kernel_ref, rules_ref, program_manifest_ref, evidence_ref
  )
  VALUES (
    successor,
    'dynamic-constructed-' || successor::text,
    p_kernel,
    p_rules,
    p_source,
    evidence
  );

  expected_cards := jsonb_array_length(candidate->'cards');

  WITH parent_programs AS MATERIALIZED (
    SELECT definition_revision_id, unlimited_basic_land
    FROM app.release_card_program
    WHERE release_id = p_parent
  ),
  raw_cards AS MATERIALIZED (
    SELECT
      (c->>'definitionRevisionId')::uuid AS definition_revision_id,
      c->>'oracleId' AS oracle_id,
      c->>'program' AS program_ref
    FROM jsonb_array_elements(candidate->'cards') c
  )
  INSERT INTO app.release_card_program(
    release_id, definition_revision_id, program_ref, unlimited_basic_land
  )
  SELECT
    successor,
    r.id,
    rc.program_ref,
    coalesce(old.unlimited_basic_land, false)
  FROM raw_cards rc
  JOIN app.card_definition_revision r
    ON r.id = rc.definition_revision_id
  JOIN app.card_definition d
    ON d.id = r.definition_id
   AND d.oracle_ref = 'scryfall:oracle:' || rc.oracle_id
  LEFT JOIN parent_programs old
    ON old.definition_revision_id = r.id;

  GET DIAGNOSTICS inserted_cards = ROW_COUNT;
  IF inserted_cards NOT BETWEEN 1 AND 50000 OR inserted_cards <> expected_cards THEN
    RAISE EXCEPTION 'Incomplete Constructed release (% vs %)', inserted_cards, expected_cards;
  END IF;

  IF (candidate->'cards'->0) ? 'standardLegal' THEN
    INSERT INTO app.release_standard_admission(release_id, definition_ids)
    SELECT successor, coalesce(array_agg(r.definition_id ORDER BY r.definition_id)
      FILTER (WHERE c->'standardLegal' = 'true'::jsonb), ARRAY[]::uuid[])
    FROM jsonb_array_elements(candidate->'cards') c
    JOIN app.card_definition_revision r ON r.id = (c->>'definitionRevisionId')::uuid
    HAVING count(*) FILTER (WHERE jsonb_typeof(c->'standardLegal') = 'boolean') = expected_cards;
    IF NOT FOUND THEN RAISE EXCEPTION 'Incomplete Standard admission'; END IF;
  END IF;

  ANALYZE app.release_card_program (release_id);
  RETURN evidence;
END
$fn$;

REVOKE ALL ON FUNCTION app.register_dynamic_constructed_release(uuid,text,text,text,text,text)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.register_dynamic_constructed_release(uuid,text,text,text,text,text)
  TO service_role;

COMMIT;
