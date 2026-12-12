BEGIN;

-- The immutable dictionary trigger probes both tables for every program.
CREATE INDEX IF NOT EXISTS game_context_release_lookup ON app.game_context(release_id);
CREATE INDEX IF NOT EXISTS accepted_match_deck_release_lookup
  ON app.command_receipt ((response_payload->'data'->>'releaseId'))
  WHERE scope='match_decks_v1' AND state='accepted';

-- Retain the exact input for cold restarts. The most recent successful
-- registration is the only generation admitting new games for this parent.
CREATE TABLE IF NOT EXISTS app.dynamic_commander_input (
  release_id uuid PRIMARY KEY REFERENCES app.qualified_release(id),
  parent uuid NOT NULL REFERENCES app.qualified_release(id),
  vocabulary text NOT NULL CHECK (octet_length(vocabulary) BETWEEN 1 AND 1048576),
  current_release boolean NOT NULL
);
ALTER TABLE app.dynamic_commander_input ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.dynamic_commander_input FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.dynamic_commander_input FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
CREATE UNIQUE INDEX IF NOT EXISTS dynamic_commander_current
  ON app.dynamic_commander_input(parent) WHERE current_release;

CREATE OR REPLACE FUNCTION app.dynamic_commander_input_for_boot(p_parent uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT jsonb_build_object('vocabulary',(
    SELECT vocabulary FROM app.dynamic_commander_input WHERE parent=p_parent AND current_release),
    'active',EXISTS(SELECT FROM app.match m WHERE m.state NOT IN ('completed','no_contest')
      AND (m.accepted_release_id=p_parent OR EXISTS (
        SELECT FROM app.dynamic_commander_input i WHERE i.parent=p_parent AND i.release_id=m.accepted_release_id))));
$$;

-- A request that raced the switch must retry against the new generation.
CREATE OR REPLACE FUNCTION app.guard_dynamic_commander_cutover() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF NEW.accepted_release_id IS NULL OR
     (TG_OP='UPDATE' AND OLD.accepted_release_id IS NOT DISTINCT FROM NEW.accepted_release_id)
  THEN RETURN NEW; END IF;
  PERFORM pg_advisory_xact_lock_shared(hashtextextended('commander-refresh:' || NEW.format_id::text,0));
  IF EXISTS(SELECT FROM app.dynamic_commander_input WHERE
      (parent=NEW.accepted_release_id AND current_release)
      OR (release_id=NEW.accepted_release_id AND NOT current_release))
  THEN RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='Commander release changed, retry admission'; END IF;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.guard_dynamic_commander_cutover() FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
CREATE OR REPLACE TRIGGER dynamic_commander_cutover BEFORE INSERT OR UPDATE OF accepted_release_id
  ON app.match FOR EACH ROW EXECUTE FUNCTION app.guard_dynamic_commander_cutover();

-- Resolve only published, unambiguous revisions for newly compiled Oracle ids.
-- An imported printing alone is not sufficient to qualify a program.
CREATE OR REPLACE FUNCTION app.dynamic_commander_additions(p_oracles uuid[]) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT coalesce(jsonb_object_agg(resolved.oracle, jsonb_build_object(
    'definitionRevisionId', resolved.revision, 'printingId', resolved.printing)), '{}'::jsonb)
  FROM (
    SELECT o.oracle, r.id AS revision, t.id AS printing,
           count(*) OVER (PARTITION BY o.oracle) AS choices
    FROM unnest(p_oracles) o(oracle)
    JOIN app.card_definition d ON d.oracle_ref = 'scryfall:oracle:' || o.oracle::text
    JOIN app.card_definition_revision r ON r.definition_id = d.id
    JOIN LATERAL (
      SELECT p.id FROM app.printing p
      WHERE p.definition_id = d.id AND app.catalogue_source_visible(p.catalogue_receipt_id)
      ORDER BY p.id LIMIT 1
    ) t ON true
    WHERE app.catalogue_source_visible(r.catalogue_receipt_id)
      AND cardinality(p_oracles) BETWEEN 1 AND 50000
  ) resolved WHERE resolved.choices = 1;
$$;

-- Trusted service only. A caller must hold the byte-exact prior approved manifest.
-- The entire successor is immutable and atomic, including its evidence digest.
CREATE OR REPLACE FUNCTION app.register_dynamic_commander_release(
  p_parent uuid, p_evidence text, p_kernel text, p_rules text, p_source text, p_manifest text
) RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET statement_timeout='45s' AS $$
DECLARE
  candidate jsonb;
  successor uuid;
  evidence text;
  n integer;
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
    OR NOT coalesce(vocab->>'rules_revision' ~ '^CR-[0-9]{8}$',false)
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
  IF EXISTS (SELECT FROM app.match WHERE accepted_release_id IS NOT NULL
      AND accepted_release_id <> successor AND state NOT IN ('completed','no_contest')
      AND format_id = (candidate->>'formatId')::uuid)
  THEN RAISE EXCEPTION 'Commander refresh deferred while games are active'; END IF;
  IF EXISTS (SELECT FROM app.qualified_release q JOIN app.dynamic_commander_input i ON i.release_id=q.id
      WHERE i.current_release AND i.parent=p_parent AND q.id=successor AND kernel_ref=p_kernel
      AND rules_ref=p_rules AND program_manifest_ref=p_source AND evidence_ref=evidence)
  THEN RETURN evidence; END IF;

  INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
    VALUES (successor,'dynamic-commander-' || successor::text,p_kernel,p_rules,p_source,evidence);
  INSERT INTO app.release_card_program(release_id,definition_revision_id,program_ref,unlimited_basic_land)
    SELECT successor, r.id, c.value->>'program', coalesce(old.unlimited_basic_land,false)
    FROM jsonb_each(candidate->'cards') c
    JOIN app.card_definition_revision r ON r.id=(c.value->>'definitionRevisionId')::uuid
    JOIN app.card_definition d ON d.id=r.definition_id AND d.oracle_ref='scryfall:oracle:' || c.key
    JOIN app.printing p ON p.id=(c.value->>'printingId')::uuid AND p.definition_id=d.id
    LEFT JOIN app.release_card_program old ON old.release_id=p_parent AND old.definition_revision_id=r.id
    WHERE app.catalogue_source_visible(p.catalogue_receipt_id)
      AND c.value->>'program' = 'sha256:' || encode(sha256(convert_to(
        'spellwake-commander-release-program-v1/' || p_source || '/' || c.key,'UTF8')), 'hex');
  GET DIAGNOSTICS n = ROW_COUNT;
  IF n NOT BETWEEN 1 AND 50000 OR n <> (SELECT count(*) FROM jsonb_object_keys(candidate->'cards'))
    OR EXISTS (SELECT FROM app.release_card_program old WHERE old.release_id=p_parent AND NOT EXISTS (
      SELECT FROM app.release_card_program added WHERE added.release_id=successor
        AND added.definition_revision_id=old.definition_revision_id))
  THEN RAISE EXCEPTION 'Incomplete Commander release'; END IF;
  UPDATE app.dynamic_commander_input SET current_release=false WHERE parent=p_parent AND current_release;
  INSERT INTO app.dynamic_commander_input(release_id,parent,vocabulary,current_release)
    VALUES (successor,p_parent,candidate->>'vocabulary',true);
  RETURN evidence;
END $$;

REVOKE ALL ON FUNCTION app.dynamic_commander_additions(uuid[]),app.dynamic_commander_input_for_boot(uuid),
  app.register_dynamic_commander_release(uuid,text,text,text,text,text)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.dynamic_commander_additions(uuid[]),app.dynamic_commander_input_for_boot(uuid),
  app.register_dynamic_commander_release(uuid,text,text,text,text,text) TO service_role;
NOTIFY pgrst, 'reload schema';
COMMIT;
