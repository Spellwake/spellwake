-- Optimize app.register_dynamic_commander_release and
-- app.register_dynamic_constructed_release so 30k-card release registration
-- completes in seconds on small PostgreSQL tiers instead of timing out at 45s:
-- 1. Replace 30,000 per-row SECURITY DEFINER calls to
--    app.catalogue_source_visible(p.catalogue_receipt_id) with a single
--    MATERIALIZED visible_receipts CTE over app.command_receipt.
-- 2. Parse candidate->'cards' once and read parent app.release_card_program
--    rows once via MATERIALIZED CTEs, checking parent completeness against
--    the RETURNING set instead of re-scanning app.release_card_program.
-- 3. Raise statement_timeout from 45s to 120s as headroom during active load.

BEGIN;

CREATE OR REPLACE FUNCTION app.register_dynamic_commander_release(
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
AS $function$
DECLARE
  candidate jsonb;
  successor uuid;
  evidence text;
  n integer;
  expected_cards integer;
  parent_count integer;
  matched_parent_count integer;
  previous jsonb;
  vocab jsonb;
BEGIN
  IF p_manifest IS NULL OR octet_length(p_manifest) NOT BETWEEN 1 AND 16777216
    OR NOT coalesce(p_kernel ~ '^sha256:[0-9a-f]{64}$' AND p_rules ~ '^sha256:[0-9a-f]{64}$'
      AND p_source ~ '^sha256:[0-9a-f]{64}$', false) THEN
    RAISE EXCEPTION 'Invalid Commander inputs';
  END IF;
  candidate := p_manifest::jsonb;
  vocab := (candidate->>'vocabulary')::jsonb;
  successor := (candidate->>'releaseId')::uuid;
  evidence := 'sha256:' || encode(sha256(convert_to(p_manifest,'UTF8')), 'hex');
  IF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-commander-v1'
    OR ('sha256:' || (vocab->>'rules_sha256')) IS DISTINCT FROM p_rules
    OR jsonb_typeof(vocab->'members') IS DISTINCT FROM 'array'
    OR NOT coalesce(vocab->>'rules_revision' ~ '^CR-[0-9]{8}(\+extra-subtypes)?$',false)
    OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'object'
    OR successor IS NULL OR successor = p_parent
    OR NOT EXISTS (SELECT FROM app.qualified_release WHERE id=p_parent AND evidence_ref=p_evidence)
    OR NOT EXISTS (SELECT FROM app.release_card_program WHERE release_id=p_parent)
    OR NOT EXISTS (SELECT FROM app.format WHERE id=(candidate->>'formatId')::uuid AND key='commander')
    OR NOT EXISTS (SELECT FROM app.legality_revision WHERE id=(candidate->>'legalityRevisionId')::uuid)
    OR NOT EXISTS (SELECT FROM app.table_profile_revision
      WHERE id=(candidate->>'profileId')::uuid AND engine_supported
        AND admission_qualification_ref=candidate->>'profileQualification')
    OR EXISTS (SELECT FROM app.private_pilot_profile WHERE release_id IN (p_parent,successor))
    OR EXISTS (SELECT FROM app.commander_pilot_member WHERE release_id IN (p_parent,successor))
  THEN RAISE EXCEPTION 'Unapproved Commander parent'; END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('commander-refresh:' || (candidate->>'formatId'),0));
  SELECT vocabulary::jsonb INTO previous FROM app.dynamic_commander_input WHERE parent=p_parent AND current_release;
  IF FOUND AND (previous->>'rules_revision' > vocab->>'rules_revision'
      OR (previous->>'rules_revision' = vocab->>'rules_revision' AND previous IS DISTINCT FROM vocab)
      OR NOT ((vocab->'members') @> (previous->'members'))) THEN
    RAISE EXCEPTION 'Commander rules regression';
  END IF;
  IF EXISTS (SELECT FROM app.qualified_release q JOIN app.dynamic_commander_input i ON i.release_id=q.id
      WHERE i.parent=p_parent AND q.id=successor AND kernel_ref=p_kernel
      AND rules_ref=p_rules AND program_manifest_ref=p_source AND evidence_ref=evidence)
  THEN
    IF NOT EXISTS (SELECT FROM app.dynamic_commander_input
        WHERE parent=p_parent AND release_id=successor AND current_release) THEN
      UPDATE app.dynamic_commander_input SET current_release=false WHERE parent=p_parent AND current_release;
      UPDATE app.dynamic_commander_input SET current_release=true WHERE parent=p_parent AND release_id=successor;
    END IF;
    RETURN evidence;
  END IF;

  INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
    VALUES (successor,'dynamic-commander-' || successor::text,p_kernel,p_rules,p_source,evidence);

  WITH visible_receipts AS MATERIALIZED (
    SELECT id
    FROM app.command_receipt
    WHERE principal_key = 'cataloguer:scryfall-metadata-v1'
      AND scope = 'catalogue_source'
      AND state = 'accepted'
  ),
  parent_programs AS MATERIALIZED (
    SELECT definition_revision_id, unlimited_basic_land
    FROM app.release_card_program
    WHERE release_id = p_parent
  ),
  raw_cards AS MATERIALIZED (
    SELECT
      c.key AS oracle_key,
      (c.value->>'definitionRevisionId')::uuid AS definition_revision_id,
      (c.value->>'printingId')::uuid AS printing_id,
      c.value->>'program' AS program_ref
    FROM jsonb_each(candidate->'cards') c
  ),
  inserted AS (
    INSERT INTO app.release_card_program(release_id,definition_revision_id,program_ref,unlimited_basic_land)
      SELECT successor, r.id, rc.program_ref, coalesce(old.unlimited_basic_land,false)
      FROM raw_cards rc
      JOIN app.card_definition_revision r ON r.id=rc.definition_revision_id
      JOIN app.card_definition d ON d.id=r.definition_id AND d.oracle_ref='scryfall:oracle:' || rc.oracle_key
      JOIN app.printing p ON p.id=rc.printing_id AND p.definition_id=d.id
      LEFT JOIN parent_programs old ON old.definition_revision_id=r.id
      WHERE (p.catalogue_receipt_id IS NULL OR p.catalogue_receipt_id IN (SELECT id FROM visible_receipts))
        AND rc.program_ref = 'sha256:' || encode(sha256(convert_to(
          'spellwake-commander-release-program-v1/' || p_source || '/' || rc.oracle_key,'UTF8')), 'hex')
    RETURNING definition_revision_id
  )
  SELECT
    (SELECT count(*) FROM raw_cards),
    (SELECT count(*) FROM inserted),
    (SELECT count(*) FROM parent_programs),
    (SELECT count(*) FROM parent_programs pp JOIN inserted ins ON ins.definition_revision_id = pp.definition_revision_id)
  INTO expected_cards, n, parent_count, matched_parent_count;

  IF n NOT BETWEEN 1 AND 50000
    OR n <> expected_cards
    OR matched_parent_count <> parent_count
  THEN RAISE EXCEPTION 'Incomplete Commander release'; END IF;

  ANALYZE app.release_card_program (release_id);
  UPDATE app.dynamic_commander_input SET current_release=false WHERE parent=p_parent AND current_release;
  INSERT INTO app.dynamic_commander_input(release_id,parent,vocabulary,current_release)
    VALUES (successor,p_parent,candidate->>'vocabulary',true);
  RETURN evidence;
END
$function$;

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

COMMIT;
