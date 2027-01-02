BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Only release_card_program receives existing-table DDL in this step.
CREATE OR REPLACE TRIGGER seal_completed_programs AFTER INSERT ON app.release_card_program
  REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION app.guard_completed_programs();

CREATE OR REPLACE FUNCTION app.claim_dynamic_release_upload(p_release uuid, p_worker uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  IF p_worker IS NULL THEN RAISE EXCEPTION 'Missing lease owner'; END IF;
  INSERT INTO app.dynamic_release_boot AS b (release_id, uploader, expires_at)
    VALUES (p_release, p_worker, clock_timestamp() + interval '120 seconds')
  ON CONFLICT (release_id) DO UPDATE
    SET uploader = excluded.uploader, expires_at = excluded.expires_at
    WHERE b.uploader IS NULL OR b.expires_at <= clock_timestamp() OR b.uploader = p_worker;
  RETURN FOUND;
END
$fn$;

-- Renewals never acquire somebody else's lease, including after expiration.
CREATE OR REPLACE FUNCTION app.renew_dynamic_release_upload(p_release uuid, p_worker uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  UPDATE app.dynamic_release_boot SET expires_at = clock_timestamp() + interval '120 seconds'
  WHERE release_id=p_release AND uploader=p_worker AND expires_at > clock_timestamp();
  RETURN FOUND;
END
$fn$;

-- Fly continues routing to Blue until every Green machine passes health
-- checks. Only a displaced current generation receives a bounded grace
-- period. Staging, health probes and retries never extend that period.
CREATE OR REPLACE FUNCTION app.guard_dynamic_commander_cutover() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  IF NEW.accepted_release_id IS NULL OR
     (TG_OP='UPDATE' AND OLD.accepted_release_id IS NOT DISTINCT FROM NEW.accepted_release_id)
  THEN RETURN NEW; END IF;
  PERFORM pg_advisory_xact_lock_shared(hashtextextended('commander-refresh:' || NEW.format_id::text,0));
  -- Check wall time after the lock wait, even in a long running transaction.
  IF EXISTS (SELECT FROM app.dynamic_commander_input WHERE
      (parent=NEW.accepted_release_id AND current_release)
      OR (release_id=NEW.accepted_release_id AND NOT current_release
          AND (admitted_until IS NULL OR admitted_until<=clock_timestamp())))
  THEN RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='Commander release changed, retry admission';
  END IF;
  RETURN NEW;
END
$fn$;

-- A legacy Constructed row has no parent column. Check the original Rust
-- seed before sealing its fully validated dictionary to the claimed parent.
CREATE OR REPLACE FUNCTION app.legacy_dynamic_release_id(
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

-- Keep the strict v110 response unchanged. Both STABLE reads use the same
-- statement snapshot, before the application compiles either dictionary.
CREATE OR REPLACE FUNCTION app.read_dynamic_commander_boot(p_parent uuid)
RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT jsonb_build_object(
    'rules', app.dynamic_commander_input_for_boot(p_parent),
    'current', (SELECT jsonb_build_object('release',release_id,'epoch',activation_epoch)
                FROM app.dynamic_commander_input WHERE parent=p_parent AND current_release));
$fn$;
REVOKE ALL ON FUNCTION app.read_dynamic_commander_boot(uuid)
  FROM PUBLIC,anon,authenticated,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_dynamic_commander_boot(uuid) TO service_role;

-- A pre-migration release has no completion proof. Its first upload validates
-- every stored binding and admission in the same transaction that seals it.
CREATE OR REPLACE FUNCTION app.read_registered_dynamic_release_pin(
  p_kind text, p_release uuid, p_pin text, p_parent uuid, p_evidence text,
  p_kernel text, p_rules text, p_source text, p_legality uuid, p_format uuid
) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $fn$
  SELECT jsonb_build_object(
    'busy', coalesce(b.expires_at > statement_timestamp(), false),
    'conflict', coalesce(q.evidence_ref <> p_pin, false),
    'pending', coalesce(b.pending,false),
    'current', CASE WHEN p_kind='commander' THEN (
      SELECT jsonb_build_object('release',i.release_id,'epoch',i.activation_epoch)
      FROM app.dynamic_commander_input i WHERE i.parent=p_parent AND i.current_release
    ) END,
    'pin', CASE WHEN q.id <> p_parent AND q.release_ref = 'dynamic-' || p_kind || '-' || q.id::text
      AND q.evidence_ref = p_pin AND q.kernel_ref = p_kernel AND q.rules_ref = p_rules
      AND q.program_manifest_ref = p_source AND b.pin=p_pin AND b.parent=p_parent
      AND b.program_count BETWEEN 1 AND 50000 AND b.admission_digest IS NOT NULL
      AND b.legality IS NOT DISTINCT FROM p_legality
      AND b.commander_format IS NOT DISTINCT FROM p_format
      AND EXISTS (SELECT FROM app.qualified_release WHERE id=p_parent AND evidence_ref=p_evidence)
      AND CASE p_kind
        WHEN 'constructed' THEN p_format IS NULL AND
          EXISTS (SELECT FROM app.release_standard_admission WHERE release_id=q.id)
        WHEN 'commander' THEN
          EXISTS (SELECT FROM app.format WHERE id=p_format AND key='commander') AND
          EXISTS (SELECT FROM app.dynamic_commander_input
            WHERE release_id=q.id AND parent=p_parent AND (current_release OR admitted_until>statement_timestamp() OR
              (b.pending AND b.predecessor IS NOT DISTINCT FROM
                (SELECT release_id FROM app.dynamic_commander_input WHERE parent=p_parent AND current_release))))
          AND NOT EXISTS (SELECT FROM app.private_pilot_profile WHERE release_id IN (p_parent,q.id))
          AND NOT EXISTS (SELECT FROM app.commander_pilot_member WHERE release_id IN (p_parent,q.id))
        ELSE false END
    THEN q.evidence_ref END)
  FROM (VALUES (p_release)) AS requested(id)
  LEFT JOIN app.qualified_release q ON q.id=requested.id
  LEFT JOIN app.dynamic_release_boot b ON b.release_id=requested.id;
$fn$;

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

-- The exact same vocabulary monotonicity rule applies to initial publication,
-- activation of a staged release and rollback to a still-admitted predecessor.
CREATE OR REPLACE FUNCTION app.check_commander_transition(previous jsonb, candidate jsonb)
RETURNS void LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $fn$
BEGIN
  IF previous IS NOT NULL AND (previous->>'rules_revision' > candidate->>'rules_revision'
    OR (previous->>'rules_revision' = candidate->>'rules_revision' AND previous IS DISTINCT FROM candidate)
    OR NOT ((candidate->'members') @> (previous->'members'))) THEN
    RAISE EXCEPTION 'Commander rules regression';
  END IF;
END
$fn$;
REVOKE ALL ON FUNCTION app.check_commander_transition(jsonb,jsonb)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

-- Compare the first observed predecessor and promotion epoch under the
-- refresh lock. The epoch distinguishes G -> B -> G from the original G.
CREATE OR REPLACE FUNCTION app.activate_dynamic_commander_release(
  p_release uuid, p_pin text, p_expected_predecessor uuid, p_expected_epoch uuid,
  p_allow_rollback boolean DEFAULT false
) RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
DECLARE
  fmt uuid;
  published app.dynamic_release_boot;
  active uuid;
  active_epoch uuid;
  active_kernel text;
  candidate_kernel text;
  previous jsonb;
  next_vocab jsonb;
  grace_end timestamptz;
BEGIN
  SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
  PERFORM pg_advisory_xact_lock(hashtextextended('commander-refresh:' || fmt::text,0));
  SELECT b.* INTO STRICT published FROM app.dynamic_release_boot b
    JOIN app.dynamic_commander_input i ON i.release_id=b.release_id AND i.parent=b.parent
    JOIN app.qualified_release q ON q.id=i.release_id AND q.evidence_ref=b.pin
    WHERE b.release_id=p_release AND b.pin=p_pin AND b.commander_format=fmt;
  SELECT i.release_id, i.activation_epoch, q.kernel_ref INTO active, active_epoch, active_kernel
    FROM app.dynamic_commander_input i JOIN app.qualified_release q ON q.id=i.release_id
    WHERE i.parent=published.parent AND i.current_release;
  IF EXISTS (SELECT FROM app.private_pilot_profile WHERE release_id IN (published.parent,p_release))
    OR EXISTS (SELECT FROM app.commander_pilot_member WHERE release_id IN (published.parent,p_release))
  THEN RAISE EXCEPTION 'Stale Commander activation'; END IF;
  -- An already committed promotion is idempotent, including a lost reply.
  IF active=p_release THEN RETURN p_pin; END IF;
  IF p_expected_predecessor IS DISTINCT FROM active OR p_expected_epoch IS DISTINCT FROM active_epoch
  THEN RAISE EXCEPTION 'Stale Commander activation'; END IF;
  SELECT i.vocabulary::jsonb, i.admitted_until, q.kernel_ref
    INTO STRICT next_vocab, grace_end, candidate_kernel
    FROM app.dynamic_commander_input i JOIN app.qualified_release q ON q.id=i.release_id
    WHERE i.release_id=p_release;
  IF NOT ((published.pending AND published.predecessor IS NOT DISTINCT FROM active)
          OR (grace_end IS NOT NULL AND grace_end>clock_timestamp()))
  THEN RAISE EXCEPTION 'Stale Commander activation'; END IF;
  -- A new legality revision or content-derived ID must not let a retired
  -- binary displace the serving kernel. Check history under the refresh lock.
  -- A staged-only release never served. Legacy rows without receipts did.
  IF p_allow_rollback IS NOT TRUE AND (NOT published.first_promotion OR
      (candidate_kernel IS DISTINCT FROM active_kernel AND EXISTS (
        SELECT FROM app.dynamic_commander_input i
        JOIN app.qualified_release q ON q.id=i.release_id
        LEFT JOIN app.dynamic_release_boot b ON b.release_id=i.release_id
        WHERE i.parent=published.parent AND NOT i.current_release
          AND q.kernel_ref=candidate_kernel AND b.first_promotion IS NOT TRUE
      )))
  THEN RAISE EXCEPTION 'Commander rollback requires explicit intent'; END IF;
  SELECT vocabulary::jsonb INTO previous FROM app.dynamic_commander_input WHERE release_id=active;
  PERFORM app.check_commander_transition(previous,next_vocab);
  UPDATE app.dynamic_commander_input
    SET current_release=false, admitted_until=clock_timestamp()+interval '15 minutes'
    WHERE release_id=active AND current_release AND admitted_until IS NULL;
  IF active IS NOT NULL AND NOT FOUND THEN RAISE EXCEPTION 'Invalid Commander admission'; END IF;
  UPDATE app.dynamic_commander_input
    SET current_release=true, admitted_until=NULL, activation_epoch=gen_random_uuid()
    WHERE release_id=p_release;
  UPDATE app.dynamic_release_boot SET pending=false, first_promotion=false, predecessor=NULL
    WHERE release_id=p_release;
  RETURN p_pin;
END
$fn$;

-- This private implementation is shared by the unchanged v110 entry points
-- and the fenced v111 RPC. Acquire the refresh lock before the lease row.
-- Claim and renewal are single-row transactions and never take refresh locks.
CREATE OR REPLACE FUNCTION app.publish_dynamic_release(
  p_kind text, p_release uuid, p_worker uuid, p_parent uuid, p_evidence text,
  p_kernel text, p_rules text, p_source text, p_manifest text
) RETURNS text LANGUAGE plpgsql SET search_path = '' AS $fn$
DECLARE
  commander boolean := p_kind='commander';
  fmt uuid;
  candidate jsonb;
  successor uuid;
  evidence text;
  recorded_legality uuid;
  previous jsonb;
  active uuid;
  active_epoch uuid;
  vocab jsonb;
  existing boolean;
  expected_cards integer;
  verified_cards integer;
  unique_cards integer;
  inherited_cards integer;
  expected_standard uuid[];
  standard_flags integer;
  admission bytea;
  staged boolean;
  receipt jsonb;
BEGIN
  IF p_kind IS NULL OR p_kind NOT IN ('constructed','commander')
    OR p_manifest IS NULL OR octet_length(p_manifest) NOT BETWEEN 1 AND 16777216
    OR NOT coalesce(p_kernel ~ '^sha256:[0-9a-f]{64}$' AND p_rules ~ '^sha256:[0-9a-f]{64}$'
      AND p_source ~ '^sha256:[0-9a-f]{64}$', false)
    OR NOT EXISTS (SELECT FROM app.qualified_release WHERE id=p_parent AND evidence_ref=p_evidence)
  THEN RAISE EXCEPTION 'Invalid dynamic release inputs'; END IF;
  evidence := 'sha256:' || encode(sha256(convert_to(p_manifest,'UTF8')), 'hex');
  IF commander THEN
    SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
    PERFORM pg_advisory_xact_lock(hashtextextended('commander-refresh:' || fmt::text,0));
  ELSE
    PERFORM pg_advisory_xact_lock(hashtextextended('constructed-refresh:' || p_parent::text,0));
  END IF;

  IF p_worker IS NOT NULL THEN
    -- Hold ownership through transaction end. Check wall time after waiting.
    PERFORM FROM app.dynamic_release_boot WHERE release_id=p_release FOR UPDATE;
    IF NOT EXISTS (SELECT FROM app.dynamic_release_boot WHERE release_id=p_release
        AND uploader=p_worker AND expires_at>clock_timestamp())
    THEN RAISE EXCEPTION 'Stale dynamic upload lease'; END IF;
  END IF;
  -- v110 still transfers and hashes the body. A completed winner avoids
  -- JSON conversion and dictionary validation on every subsequent upload.
  SELECT release_id, legality INTO successor, recorded_legality
    FROM app.dynamic_release_boot WHERE pin=evidence;
  IF FOUND AND (p_release IS NULL OR p_release=successor) THEN
    receipt := app.read_registered_dynamic_release_pin(p_kind,successor,evidence,p_parent,
        p_evidence,p_kernel,p_rules,p_source,recorded_legality,fmt);
    IF receipt->>'pin'=evidence THEN
      -- v110 carries neither a boot generation nor rollback authorization.
      -- It can reuse the serving release, never replace it on a restart.
      IF commander AND p_worker IS NULL AND (receipt#>>'{current,release}')::uuid IS DISTINCT FROM successor
      THEN RAISE EXCEPTION 'Legacy Commander cutover requires explicit activation'; END IF;
      RETURN evidence;
    END IF;
  END IF;

  candidate := p_manifest::jsonb;
  successor := (candidate->>'releaseId')::uuid;
  IF successor IS NULL OR successor=p_parent OR (p_release IS NOT NULL AND p_release<>successor)
  THEN RAISE EXCEPTION 'Invalid dynamic release identity'; END IF;
  IF commander THEN
    vocab := (candidate->>'vocabulary')::jsonb;
    IF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-commander-v1'
      OR ('sha256:' || (vocab->>'rules_sha256')) IS DISTINCT FROM p_rules
      OR jsonb_typeof(vocab->'members') IS DISTINCT FROM 'array'
      OR NOT coalesce(vocab->>'rules_revision' ~ '^CR-[0-9]{8}(\+extra-subtypes)?$',false)
      OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'object'
      OR (candidate->>'formatId')::uuid IS DISTINCT FROM fmt
      OR NOT EXISTS (SELECT FROM app.release_card_program WHERE release_id=p_parent)
      OR NOT EXISTS (SELECT FROM app.legality_revision WHERE id=(candidate->>'legalityRevisionId')::uuid)
      OR NOT EXISTS (SELECT FROM app.table_profile_revision
        WHERE id=(candidate->>'profileId')::uuid AND engine_supported
          AND admission_qualification_ref=candidate->>'profileQualification')
      OR EXISTS (SELECT FROM app.private_pilot_profile WHERE release_id IN (p_parent,successor))
      OR EXISTS (SELECT FROM app.commander_pilot_member WHERE release_id IN (p_parent,successor))
    THEN RAISE EXCEPTION 'Unapproved Commander parent'; END IF;
    SELECT release_id, activation_epoch, vocabulary::jsonb INTO active, active_epoch, previous
      FROM app.dynamic_commander_input WHERE parent=p_parent AND current_release;
    PERFORM app.check_commander_transition(previous,vocab);
    IF p_worker IS NULL AND active IS NOT NULL AND active<>successor
    THEN RAISE EXCEPTION 'Legacy Commander cutover requires explicit activation'; END IF;
  ELSIF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-constructed-v2'
    OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'array'
  THEN RAISE EXCEPTION 'Invalid Constructed manifest schema'; END IF;

  IF p_worker IS NULL THEN
    INSERT INTO app.dynamic_release_boot(release_id) VALUES(successor) ON CONFLICT DO NOTHING;
    PERFORM FROM app.dynamic_release_boot WHERE release_id=successor FOR UPDATE;
  END IF;
  -- Serialize legacy validation with the statement-level dictionary guard.
  PERFORM FROM app.qualified_release WHERE id=successor FOR UPDATE;
  existing := FOUND;
  IF existing THEN
    IF NOT EXISTS (SELECT FROM app.dynamic_release_boot WHERE release_id=successor AND pin=evidence)
      AND successor IS DISTINCT FROM app.legacy_dynamic_release_id(
        p_kind,p_parent,p_evidence,p_kernel,p_rules,p_source,(candidate->>'legalityRevisionId')::uuid)
    THEN RAISE EXCEPTION 'Invalid legacy release identity'; END IF;
    IF NOT EXISTS (SELECT FROM app.qualified_release WHERE id=successor
      AND release_ref='dynamic-' || p_kind || '-' || successor::text
      AND kernel_ref=p_kernel AND rules_ref=p_rules AND program_manifest_ref=p_source
      AND evidence_ref=evidence)
    THEN RAISE EXCEPTION 'Dynamic release binding mismatch'; END IF;
  ELSE
    INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
      VALUES (successor,'dynamic-' || p_kind || '-' || successor::text,p_kernel,p_rules,p_source,evidence);
  END IF;

  -- Use exactly the same validated rows for a new insert and for verifying a
  -- pre-migration dictionary. Counts alone cannot detect substituted programs.
  WITH visible AS MATERIALIZED (
    SELECT id FROM app.command_receipt
    WHERE principal_key='cataloguer:scryfall-metadata-v1' AND scope='catalogue_source' AND state='accepted'
  ), raw_cards AS MATERIALIZED (
    SELECT c.key AS oracle_id, c.value AS card
      FROM jsonb_each(CASE WHEN commander THEN candidate->'cards' ELSE '{}'::jsonb END) c
    UNION ALL
    SELECT c->>'oracleId', c
      FROM jsonb_array_elements(CASE WHEN commander THEN '[]'::jsonb ELSE candidate->'cards' END) c
  ), parent_programs AS MATERIALIZED (
    SELECT definition_revision_id, unlimited_basic_land FROM app.release_card_program WHERE release_id=p_parent
  ), validated AS MATERIALIZED (
    SELECT r.id AS revision, r.definition_id, raw.card->>'program' AS program,
      coalesce(old.unlimited_basic_land,false) AS unlimited, raw.card->'standardLegal' AS standard,
      old.definition_revision_id IS NOT NULL AS inherited
    FROM raw_cards raw
    JOIN app.card_definition_revision r ON r.id=(raw.card->>'definitionRevisionId')::uuid
    JOIN app.card_definition d ON d.id=r.definition_id AND d.oracle_ref='scryfall:oracle:' || raw.oracle_id
    LEFT JOIN parent_programs old ON old.definition_revision_id=r.id
    LEFT JOIN app.printing p ON commander AND p.id=(raw.card->>'printingId')::uuid AND p.definition_id=d.id
    WHERE (r.catalogue_receipt_id IS NULL OR r.catalogue_receipt_id IN (SELECT id FROM visible))
      AND (NOT commander OR (p.id IS NOT NULL
        AND (p.catalogue_receipt_id IS NULL OR p.catalogue_receipt_id IN (SELECT id FROM visible))
        AND raw.card->>'program' = 'sha256:' || encode(sha256(convert_to(
          'spellwake-commander-release-program-v1/' || p_source || '/' || raw.oracle_id,'UTF8')), 'hex')))
  ), inserted AS (
    INSERT INTO app.release_card_program(release_id,definition_revision_id,program_ref,unlimited_basic_land)
      SELECT successor,revision,program,unlimited FROM validated WHERE NOT existing
    RETURNING definition_revision_id
  )
  SELECT (SELECT count(*) FROM raw_cards),
    CASE WHEN existing THEN (SELECT count(*) FROM validated v JOIN app.release_card_program r
      ON r.release_id=successor AND r.definition_revision_id=v.revision
      AND r.program_ref=v.program AND r.unlimited_basic_land=v.unlimited)
      ELSE (SELECT count(*) FROM inserted) END,
    count(DISTINCT revision), count(*) FILTER (WHERE inherited),
    coalesce(array_agg(definition_id ORDER BY definition_id) FILTER (WHERE standard='true'::jsonb), ARRAY[]::uuid[]),
    count(*) FILTER (WHERE jsonb_typeof(standard)='boolean')
  INTO expected_cards,verified_cards,unique_cards,inherited_cards,expected_standard,standard_flags
  FROM validated;

  IF expected_cards NOT BETWEEN 1 AND 50000 OR verified_cards<>expected_cards OR unique_cards<>expected_cards
    OR (existing AND expected_cards<>(SELECT count(*) FROM app.release_card_program WHERE release_id=successor))
    OR (commander AND inherited_cards<>(SELECT count(*) FROM app.release_card_program WHERE release_id=p_parent))
  THEN
    IF commander THEN RAISE EXCEPTION 'Incomplete Commander release'; END IF;
    RAISE EXCEPTION 'Incomplete Constructed release';
  END IF;
  IF commander THEN
    IF existing THEN
      IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=successor
          AND parent=p_parent AND vocabulary=candidate->>'vocabulary')
      THEN RAISE EXCEPTION 'Incomplete Commander admission'; END IF;
    ELSE
      INSERT INTO app.dynamic_commander_input(release_id,parent,vocabulary,current_release)
        VALUES (successor,p_parent,candidate->>'vocabulary',false);
    END IF;
    admission := sha256(convert_to((candidate - 'cards')::text,'UTF8'));
  ELSIF (candidate->'cards'->0) ? 'standardLegal' THEN
    IF standard_flags<>expected_cards THEN RAISE EXCEPTION 'Incomplete Standard admission'; END IF;
    IF existing THEN
      IF NOT EXISTS (SELECT FROM app.release_standard_admission WHERE release_id=successor
          AND definition_ids=expected_standard)
      THEN RAISE EXCEPTION 'Incomplete Standard admission'; END IF;
    ELSE
      INSERT INTO app.release_standard_admission(release_id,definition_ids)
        VALUES (successor,expected_standard);
    END IF;
    admission := sha256(convert_to(expected_standard::text,'UTF8'));
  ELSE
    -- Older callers can still publish manifests without Standard decisions,
    -- but those releases have no admission proof and never qualify for reuse.
    IF p_worker IS NOT NULL OR standard_flags<>0 OR EXISTS (
        SELECT FROM app.release_standard_admission WHERE release_id=successor)
    THEN RAISE EXCEPTION 'Missing Standard admission'; END IF;
    RETURN evidence;
  END IF;

  IF NOT existing THEN ANALYZE app.release_card_program (release_id); END IF;
  staged := commander AND active IS DISTINCT FROM successor;
  UPDATE app.dynamic_release_boot b
    SET parent=p_parent, pin=evidence, uploader=NULL, expires_at=NULL,
      legality=(candidate->>'legalityRevisionId')::uuid, commander_format=fmt,
      program_count=verified_cards, admission_digest=admission, pending=staged,
      first_promotion=staged AND (NOT existing OR b.first_promotion),
      predecessor=CASE WHEN staged THEN active END
    WHERE b.release_id=successor AND (b.pin IS NULL OR (b.parent=p_parent AND b.pin=evidence
      AND b.admission_digest=admission AND b.program_count=verified_cards));
  IF NOT FOUND THEN RAISE EXCEPTION 'Dynamic release binding mismatch'; END IF;
  IF staged AND p_worker IS NULL THEN
    RETURN app.activate_dynamic_commander_release(successor,evidence,active,active_epoch,false);
  END IF;
  RETURN evidence;
END
$fn$;
REVOKE ALL ON FUNCTION app.publish_dynamic_release(text,uuid,uuid,uuid,text,text,text,text,text)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.register_leased_dynamic_release(
  p_kind text, p_release uuid, p_worker uuid, p_parent uuid, p_evidence text,
  p_kernel text, p_rules text, p_source text, p_manifest text
) RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET statement_timeout = '120s' AS $fn$
BEGIN
  IF p_worker IS NULL OR p_release IS NULL THEN RAISE EXCEPTION 'Missing upload lease'; END IF;
  RETURN app.publish_dynamic_release(p_kind,p_release,p_worker,p_parent,p_evidence,p_kernel,p_rules,p_source,p_manifest);
END
$fn$;

-- Only first-time v110 bootstrap activates inline. Before restoring a v110
-- image, read the serving generation with read_dynamic_commander_boot. Verify
-- the exact target pin with read_registered_dynamic_release_pin. On a miss,
-- claim and register its original manifest via register_leased_dynamic_release.
-- Call activate_dynamic_commander_release with the target ID, verified pin,
-- observed predecessor and epoch, and true. Confirm the target is current
-- before restarting v110. A stale generation or rules regression must abort.
CREATE OR REPLACE FUNCTION app.register_dynamic_constructed_release(
  p_parent uuid, p_evidence text, p_kernel text, p_rules text, p_source text, p_manifest text
) RETURNS text LANGUAGE sql SECURITY DEFINER SET search_path = '' SET statement_timeout = '120s' AS $fn$
  SELECT app.publish_dynamic_release('constructed',NULL,NULL,p_parent,p_evidence,p_kernel,p_rules,p_source,p_manifest);
$fn$;

CREATE OR REPLACE FUNCTION app.register_dynamic_commander_release(
  p_parent uuid, p_evidence text, p_kernel text, p_rules text, p_source text, p_manifest text
) RETURNS text LANGUAGE sql SECURITY DEFINER SET search_path = '' SET statement_timeout = '120s' AS $fn$
  SELECT app.publish_dynamic_release('commander',NULL,NULL,p_parent,p_evidence,p_kernel,p_rules,p_source,p_manifest);
$fn$;

REVOKE ALL ON FUNCTION app.read_registered_dynamic_release_pin(text,uuid,text,uuid,text,text,text,text,uuid,uuid),
  app.claim_dynamic_release_upload(uuid,uuid), app.renew_dynamic_release_upload(uuid,uuid),
  app.register_leased_dynamic_release(text,uuid,uuid,uuid,text,text,text,text,text),
  app.activate_dynamic_commander_release(uuid,text,uuid,uuid,boolean)
  FROM PUBLIC,anon,authenticated,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_registered_dynamic_release_pin(text,uuid,text,uuid,text,text,text,text,uuid,uuid),
  app.claim_dynamic_release_upload(uuid,uuid), app.renew_dynamic_release_upload(uuid,uuid),
  app.register_leased_dynamic_release(text,uuid,uuid,uuid,text,text,text,text,text),
  app.activate_dynamic_commander_release(uuid,text,uuid,uuid,boolean)
  TO service_role;

NOTIFY pgrst, 'reload schema';
COMMIT;
