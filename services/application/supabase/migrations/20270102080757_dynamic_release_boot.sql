BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- An upload lease is never proof of registration. Only the registration
-- transaction can replace it with a completion record, after validating all
-- cards. No lease transaction takes a refresh lock or locks a release row.
CREATE TABLE app.dynamic_release_boot (
  release_id uuid PRIMARY KEY,
  uploader uuid,
  expires_at timestamptz,
  parent uuid,
  pin text UNIQUE,
  legality uuid,
  commander_format uuid,
  CHECK ((uploader IS NULL) = (expires_at IS NULL)),
  CHECK ((parent IS NULL) = (pin IS NULL))
);
ALTER TABLE app.dynamic_release_boot ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.dynamic_release_boot FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.dynamic_release_boot FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.claim_dynamic_release_upload(p_release uuid, p_worker uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  INSERT INTO app.dynamic_release_boot AS b (release_id, uploader, expires_at)
    VALUES (p_release, p_worker, clock_timestamp() + interval '120 seconds')
  ON CONFLICT (release_id) DO UPDATE
    SET uploader = excluded.uploader, expires_at = excluded.expires_at
    WHERE b.uploader IS NULL OR b.expires_at <= clock_timestamp() OR b.uploader = p_worker;
  RETURN FOUND;
END
$fn$;

-- v110 lacks completion records. Reproduce both Rust UUIDv8 seeds to bind
-- the parent, evidence and legality revision for pre-migration releases.
CREATE FUNCTION app.legacy_dynamic_release_id(
  p_kind text, p_parent uuid, p_evidence text, p_kernel text, p_rules text, p_source text, p_legality uuid
) RETURNS uuid LANGUAGE sql IMMUTABLE STRICT SET search_path = '' AS $fn$
  WITH seed AS (
    SELECT sha256(convert_to(CASE p_kind
      WHEN 'constructed' THEN 'dynamic-constructed-v3/' || p_parent::text || '/' || p_evidence
        || '/' || p_kernel || '/' || p_source || '/' || p_rules || '/' || p_legality::text
      WHEN 'commander' THEN 'dynamic-commander-v2/' || p_parent::text || '/' || p_evidence
        || '/' || p_kernel || '/' || p_rules || '/' || p_source || '/' || p_legality::text
      END, 'UTF8')) AS h
  )
  SELECT encode(substr(set_byte(set_byte(h, 6, (get_byte(h, 6) & 15) | 128),
    8, (get_byte(h, 8) & 63) | 128), 1, 16), 'hex')::uuid FROM seed;
$fn$;
REVOKE ALL ON FUNCTION app.legacy_dynamic_release_id(text,uuid,text,text,text,text,uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ORDER BY ... LIMIT 1 keeps program existence checks on the composite
-- index even when one release accounts for a large fraction of the table.
-- Both formats publish their final marker *after* the program count check,
-- atomically with immutable qualified_release and release_card_program rows.
-- Historical Commander generations must go through the regression/cutover path.
CREATE FUNCTION app.read_registered_dynamic_release_pin(
  p_kind text, p_release uuid, p_pin text, p_parent uuid, p_evidence text,
  p_kernel text, p_rules text, p_source text, p_legality uuid, p_format uuid
) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT jsonb_build_object(
    'busy', coalesce(b.expires_at > statement_timestamp(), false),
    'conflict', coalesce(q.evidence_ref <> p_pin, false),
    'pin', CASE WHEN q.id <> p_parent AND q.release_ref = 'dynamic-' || p_kind || '-' || q.id::text
      AND q.evidence_ref = p_pin AND q.kernel_ref = p_kernel AND q.rules_ref = p_rules
      AND q.program_manifest_ref = p_source
      AND CASE WHEN b.pin IS NULL THEN p_release = app.legacy_dynamic_release_id(
        p_kind,p_parent,p_evidence,p_kernel,p_rules,p_source,p_legality)
        ELSE b.pin = p_pin AND b.parent = p_parent
          AND b.legality IS NOT DISTINCT FROM p_legality
          AND b.commander_format IS NOT DISTINCT FROM p_format END
      AND EXISTS (SELECT FROM app.qualified_release WHERE id=p_parent AND evidence_ref=p_evidence)
      AND (SELECT definition_revision_id FROM app.release_card_program WHERE release_id=q.id
        ORDER BY definition_revision_id LIMIT 1) IS NOT NULL
      AND CASE p_kind
        WHEN 'constructed' THEN
          p_format IS NULL
          AND EXISTS (SELECT FROM app.release_standard_admission WHERE release_id=q.id)
        WHEN 'commander' THEN
          EXISTS (SELECT FROM app.format WHERE id=p_format AND key='commander') AND
          EXISTS (SELECT FROM app.dynamic_commander_input
            WHERE release_id=q.id AND parent=p_parent AND current_release)
          AND (SELECT definition_revision_id FROM app.release_card_program WHERE release_id=p_parent
            ORDER BY definition_revision_id LIMIT 1) IS NOT NULL
          AND NOT EXISTS (SELECT FROM app.private_pilot_profile WHERE release_id IN (p_parent,q.id))
          AND NOT EXISTS (SELECT FROM app.commander_pilot_member WHERE release_id IN (p_parent,q.id))
        ELSE false END
    THEN q.evidence_ref END)
  FROM (VALUES (p_release)) AS requested(id)
  LEFT JOIN app.qualified_release q ON q.id=requested.id
  LEFT JOIN app.dynamic_release_boot b ON b.release_id=requested.id;
$fn$;

REVOKE ALL ON FUNCTION app.read_registered_dynamic_release_pin(text,uuid,text,uuid,text,text,text,text,uuid,uuid),
  app.claim_dynamic_release_upload(uuid,uuid) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_registered_dynamic_release_pin(text,uuid,text,uuid,text,text,text,text,uuid,uuid),
  app.claim_dynamic_release_upload(uuid,uuid) TO service_role;

-- The caller caps pages below the transport's 1 MiB response limit. Keep
-- Oracle probes indexed even for custom plans. Only published revisions and
-- printings participate, with duplicates/ambiguous choices still excluded.
CREATE OR REPLACE FUNCTION app.dynamic_commander_additions(p_oracles uuid[]) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  WITH visible AS MATERIALIZED (
    SELECT id FROM app.command_receipt
    WHERE principal_key='cataloguer:scryfall-metadata-v1' AND scope='catalogue_source' AND state='accepted'
  )
  SELECT coalesce(jsonb_object_agg(resolved.oracle, jsonb_build_object(
    'definitionRevisionId', resolved.revision, 'printingId', resolved.printing)), '{}'::jsonb)
  FROM (
    SELECT o.oracle, r.id AS revision, t.id AS printing,
           count(*) OVER (PARTITION BY o.oracle) AS choices
    FROM unnest(p_oracles) o(oracle)
    JOIN LATERAL (
      SELECT id FROM app.card_definition
      WHERE oracle_ref = 'scryfall:oracle:' || o.oracle::text LIMIT 1
    ) d ON true
    JOIN LATERAL (
      SELECT id FROM app.card_definition_revision
      WHERE definition_id=d.id AND (catalogue_receipt_id IS NULL OR catalogue_receipt_id IN (SELECT id FROM visible))
      LIMIT 2
    ) r ON true
    JOIN LATERAL (
      SELECT id FROM app.printing
      WHERE definition_id=d.id AND (catalogue_receipt_id IS NULL OR catalogue_receipt_id IN (SELECT id FROM visible))
      ORDER BY id LIMIT 1
    ) t ON true
    WHERE cardinality(p_oracles) BETWEEN 1 AND 50000
  ) resolved WHERE resolved.choices = 1;
$fn$;

-- The completion record shares the registration transaction. Leases can
-- expire or be taken over without changing its parent or accepted evidence.
CREATE FUNCTION app.finish_dynamic_release(
  p_release uuid, p_parent uuid, p_pin text, p_legality uuid, p_format uuid
)
RETURNS text LANGUAGE plpgsql SET search_path = '' AS $fn$
BEGIN
  INSERT INTO app.dynamic_release_boot AS b (release_id, parent, pin, legality, commander_format)
    VALUES (p_release, p_parent, p_pin, p_legality, p_format)
  ON CONFLICT (release_id) DO UPDATE
    SET parent=excluded.parent, pin=excluded.pin, uploader=NULL, expires_at=NULL,
        legality=excluded.legality, commander_format=excluded.commander_format
    WHERE b.pin IS NULL OR (b.parent=p_parent AND b.pin=p_pin);
  IF NOT FOUND THEN RAISE EXCEPTION 'Dynamic release binding mismatch'; END IF;
  RETURN p_pin;
END
$fn$;
REVOKE ALL ON FUNCTION app.finish_dynamic_release(uuid,uuid,text,uuid,uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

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
  recorded_legality uuid;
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

  -- Hash once before waiting. The next statement gets a fresh READ COMMITTED
  -- snapshot and probes the winner by digest before any jsonb conversion.
  evidence := 'sha256:' || encode(sha256(convert_to(p_manifest, 'UTF8')), 'hex');
  PERFORM pg_advisory_xact_lock(hashtextextended('constructed-refresh:' || p_parent::text,0));
  SELECT b.release_id, b.legality INTO successor, recorded_legality
    FROM app.dynamic_release_boot b WHERE b.pin=evidence;
  IF FOUND AND app.read_registered_dynamic_release_pin(
      'constructed',successor,evidence,p_parent,p_evidence,p_kernel,p_rules,p_source,recorded_legality,NULL
    )->>'pin' = evidence THEN
    RETURN evidence;
  END IF;

  candidate := p_manifest::jsonb;
  successor := (candidate->>'releaseId')::uuid;

  IF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-constructed-v2'
    OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'array'
  THEN
    RAISE EXCEPTION 'Invalid Constructed manifest schema';
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.qualified_release q
    WHERE q.id = successor
      AND q.release_ref = 'dynamic-constructed-' || successor::text
      AND q.kernel_ref = p_kernel
      AND q.rules_ref = p_rules
      AND q.program_manifest_ref = p_source
      AND q.evidence_ref = evidence
      AND (SELECT definition_revision_id FROM app.release_card_program WHERE release_id=successor
        ORDER BY definition_revision_id LIMIT 1) IS NOT NULL
      AND (NOT ((candidate->'cards'->0) ? 'standardLegal') OR
        EXISTS (SELECT FROM app.release_standard_admission WHERE release_id=successor))
  ) THEN
    RETURN app.finish_dynamic_release(successor, p_parent, evidence,
      (candidate->>'legalityRevisionId')::uuid, NULL);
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
  RETURN app.finish_dynamic_release(successor, p_parent, evidence,
    (candidate->>'legalityRevisionId')::uuid, NULL);
END
$fn$;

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
  recorded_legality uuid;
  evidence text;
  n integer;
  expected_cards integer;
  parent_count integer;
  matched_parent_count integer;
  previous jsonb;
  vocab jsonb;
  commander_format uuid;
BEGIN
  IF p_manifest IS NULL OR octet_length(p_manifest) NOT BETWEEN 1 AND 16777216
    OR NOT coalesce(p_kernel ~ '^sha256:[0-9a-f]{64}$' AND p_rules ~ '^sha256:[0-9a-f]{64}$'
      AND p_source ~ '^sha256:[0-9a-f]{64}$', false) THEN
    RAISE EXCEPTION 'Invalid Commander inputs';
  END IF;
  -- Hash once before waiting. The next statement gets a fresh READ COMMITTED
  -- snapshot and probes the winner by digest before any jsonb conversion.
  evidence := 'sha256:' || encode(sha256(convert_to(p_manifest, 'UTF8')), 'hex');
  SELECT id INTO STRICT commander_format FROM app.format WHERE key='commander';
  PERFORM pg_advisory_xact_lock(hashtextextended('commander-refresh:' || commander_format::text,0));
  SELECT b.release_id, b.legality INTO successor, recorded_legality
    FROM app.dynamic_release_boot b WHERE b.pin=evidence;
  IF FOUND AND app.read_registered_dynamic_release_pin(
      'commander',successor,evidence,p_parent,p_evidence,p_kernel,p_rules,p_source,recorded_legality,commander_format
    )->>'pin' = evidence THEN
    RETURN evidence;
  END IF;

  candidate := p_manifest::jsonb;
  vocab := (candidate->>'vocabulary')::jsonb;
  successor := (candidate->>'releaseId')::uuid;
  IF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-commander-v1'
    OR ('sha256:' || (vocab->>'rules_sha256')) IS DISTINCT FROM p_rules
    OR jsonb_typeof(vocab->'members') IS DISTINCT FROM 'array'
    OR NOT coalesce(vocab->>'rules_revision' ~ '^CR-[0-9]{8}(\+extra-subtypes)?$',false)
    OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'object'
    OR successor IS NULL OR successor = p_parent
    OR NOT EXISTS (SELECT FROM app.qualified_release WHERE id=p_parent AND evidence_ref=p_evidence)
    OR (SELECT definition_revision_id FROM app.release_card_program WHERE release_id=p_parent
        ORDER BY definition_revision_id LIMIT 1) IS NULL
    OR NOT EXISTS (SELECT FROM app.format WHERE id=(candidate->>'formatId')::uuid AND key='commander')
    OR NOT EXISTS (SELECT FROM app.legality_revision WHERE id=(candidate->>'legalityRevisionId')::uuid)
    OR NOT EXISTS (SELECT FROM app.table_profile_revision
      WHERE id=(candidate->>'profileId')::uuid AND engine_supported
        AND admission_qualification_ref=candidate->>'profileQualification')
    OR EXISTS (SELECT FROM app.private_pilot_profile WHERE release_id IN (p_parent,successor))
    OR EXISTS (SELECT FROM app.commander_pilot_member WHERE release_id IN (p_parent,successor))
  THEN RAISE EXCEPTION 'Unapproved Commander parent'; END IF;

  SELECT vocabulary::jsonb INTO previous FROM app.dynamic_commander_input WHERE parent=p_parent AND current_release;
  IF FOUND AND (previous->>'rules_revision' > vocab->>'rules_revision'
      OR (previous->>'rules_revision' = vocab->>'rules_revision' AND previous IS DISTINCT FROM vocab)
      OR NOT ((vocab->'members') @> (previous->'members'))) THEN
    RAISE EXCEPTION 'Commander rules regression';
  END IF;
  IF EXISTS (SELECT FROM app.qualified_release q JOIN app.dynamic_commander_input i ON i.release_id=q.id
      WHERE i.parent=p_parent AND q.id=successor AND kernel_ref=p_kernel
      AND q.release_ref = 'dynamic-commander-' || successor::text
      AND rules_ref=p_rules AND program_manifest_ref=p_source AND evidence_ref=evidence
      AND (SELECT definition_revision_id FROM app.release_card_program WHERE release_id=successor
        ORDER BY definition_revision_id LIMIT 1) IS NOT NULL)
  THEN
    IF NOT EXISTS (SELECT FROM app.dynamic_commander_input
        WHERE parent=p_parent AND release_id=successor AND current_release) THEN
      UPDATE app.dynamic_commander_input SET current_release=false WHERE parent=p_parent AND current_release;
      UPDATE app.dynamic_commander_input SET current_release=true WHERE parent=p_parent AND release_id=successor;
    END IF;
    RETURN app.finish_dynamic_release(successor, p_parent, evidence,
      (candidate->>'legalityRevisionId')::uuid, commander_format);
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
  RETURN app.finish_dynamic_release(successor, p_parent, evidence,
    (candidate->>'legalityRevisionId')::uuid, commander_format);
END
$function$;

NOTIFY pgrst, 'reload schema';
COMMIT;
