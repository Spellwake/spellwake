-- Run in a local database with a published dynamic Commander catalog.
BEGIN;
SET LOCAL plpgsql.check_asserts = on;
-- Exercise the actual admission trigger without creating a match.
CREATE TEMP TABLE commander_admission_probe(format_id uuid,accepted_release_id uuid) ON COMMIT DROP;
CREATE TRIGGER admission_check BEFORE INSERT OR UPDATE OF accepted_release_id
  ON commander_admission_probe FOR EACH ROW EXECUTE FUNCTION app.guard_dynamic_commander_cutover();
DO $$
DECLARE
  parent app.qualified_release;
  successor uuid := gen_random_uuid();
  candidate text;
  source_id text := 'sha256:' || repeat('a', 64);
  approved text;
  green uuid := gen_random_uuid();
  worker uuid := gen_random_uuid();
  green_pin text;
  boot jsonb;
  n integer;
  proc regprocedure;
  runtime_role name;
BEGIN
  FOREACH runtime_role IN ARRAY ARRAY['anon','authenticated','service_role','supabase_auth_admin']::name[] LOOP
    ASSERT NOT has_any_column_privilege(runtime_role,'app.dynamic_commander_input','SELECT');
    ASSERT NOT has_function_privilege(runtime_role,'app.guard_dynamic_commander_cutover()','EXECUTE');
  END LOOP;
  FOREACH proc IN ARRAY ARRAY[
    'app.dynamic_commander_additions(uuid[])'::regprocedure,
    'app.dynamic_commander_input_for_boot(uuid)'::regprocedure,
    'app.read_dynamic_commander_boot(uuid)'::regprocedure,
    'app.activate_dynamic_commander_release(uuid,text,uuid,uuid,boolean)'::regprocedure,
    'app.register_dynamic_commander_release(uuid,text,text,text,text,text)'::regprocedure
  ] LOOP
    ASSERT NOT has_function_privilege('anon',proc,'EXECUTE');
    ASSERT NOT has_function_privilege('authenticated',proc,'EXECUTE');
    ASSERT NOT has_function_privilege('supabase_auth_admin',proc,'EXECUTE');
    ASSERT has_function_privilege('service_role',proc,'EXECUTE');
  END LOOP;
  SELECT * INTO parent FROM app.qualified_release q
    WHERE release_ref LIKE 'local-%'
      AND NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE app.dynamic_commander_input.parent=q.id)
    ORDER BY (SELECT count(*) FROM app.release_card_program
      WHERE release_id=q.id) DESC LIMIT 1;
  IF NOT FOUND THEN RAISE NOTICE 'No local dynamic catalog, checked permissions only'; RETURN; END IF;
  SELECT count(*), jsonb_build_object('schema','spellwake-accepted-commander-v1','releaseId',successor,
    'vocabulary',jsonb_build_object('rules_sha256',substr(parent.rules_ref,8),
      'members',jsonb_build_array('Advisor'),'rules_revision','CR-20261106')::text,
    'formatId',(SELECT id FROM app.format WHERE key='commander'),
    'legalityRevisionId',(SELECT id FROM app.legality_revision ORDER BY effective_at DESC LIMIT 1),
    'profileId',profile.id,'profileQualification',profile.admission_qualification_ref,
    'cards',jsonb_object_agg(substr(d.oracle_ref,17),jsonb_build_object(
      'definitionRevisionId',r.id,'printingId',p.id,'program','sha256:' ||
      encode(sha256(convert_to('spellwake-commander-release-program-v1/' || source_id || '/' ||
        substr(d.oracle_ref,17),'UTF8')),'hex'))))::text
  INTO n,candidate
  FROM app.release_card_program cp JOIN app.card_definition_revision r ON cp.definition_revision_id=r.id
  JOIN app.card_definition d ON d.id=r.definition_id
  CROSS JOIN LATERAL (SELECT id,admission_qualification_ref FROM app.table_profile_revision
      WHERE key='commander_ffa' AND engine_supported AND admission_qualification_ref IS NOT NULL
      ORDER BY id LIMIT 1) profile
  JOIN LATERAL (SELECT id FROM app.printing WHERE definition_id=d.id ORDER BY id LIMIT 1) p ON true
  WHERE cp.release_id=parent.id GROUP BY profile.id,profile.admission_qualification_ref;
  ASSERT n>0;
  ASSERT app.dynamic_commander_additions(ARRAY['852c38fe-8bfa-420b-b961-7b91af9b38d1'::uuid])
    ? '852c38fe-8bfa-420b-b961-7b91af9b38d1';
  BEGIN
    PERFORM app.register_dynamic_commander_release(parent.id,parent.evidence_ref,parent.kernel_ref,
      parent.rules_ref,'sha256:' || repeat('b',64),candidate);
    RAISE EXCEPTION 'invalid program proof accepted';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM <> 'Incomplete Commander release' THEN RAISE; END IF;
  END;
  ASSERT NOT EXISTS (SELECT FROM app.qualified_release WHERE id=successor);
  approved := app.register_dynamic_commander_release(parent.id,parent.evidence_ref,parent.kernel_ref,
    parent.rules_ref,source_id,candidate);
  ASSERT approved = 'sha256:' || encode(sha256(convert_to(candidate,'UTF8')),'hex');
  ASSERT app.dynamic_commander_input_for_boot(parent.id)->>'vocabulary' = candidate::jsonb->>'vocabulary';
  ASSERT approved = app.register_dynamic_commander_release(parent.id,parent.evidence_ref,parent.kernel_ref,
    parent.rules_ref,source_id,candidate);
  -- Displace the original release through the actual promotion path.
  boot := app.read_dynamic_commander_boot(parent.id);
  ASSERT app.claim_dynamic_release_upload(green,worker);
  green_pin := app.register_leased_dynamic_release('commander',green,worker,parent.id,
    parent.evidence_ref,parent.kernel_ref,parent.rules_ref,source_id,
    jsonb_set(candidate::jsonb,'{releaseId}',to_jsonb(green))::text);
  PERFORM app.activate_dynamic_commander_release(green,green_pin,successor,
    (boot#>>'{current,epoch}')::uuid,false);
  boot := app.read_dynamic_commander_boot(parent.id);
  ASSERT (boot#>>'{current,release}')::uuid = green;
  BEGIN
    PERFORM app.register_dynamic_commander_release(parent.id,parent.evidence_ref,parent.kernel_ref,
      parent.rules_ref,source_id,candidate);
    RAISE EXCEPTION 'legacy registration reversed a serving release';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM <> 'Legacy Commander cutover requires explicit activation' THEN RAISE; END IF;
  END;
  ASSERT app.read_dynamic_commander_boot(parent.id) = boot;
  ASSERT approved = app.activate_dynamic_commander_release(successor,approved,green,
    (boot#>>'{current,epoch}')::uuid,true);
  ASSERT EXISTS (SELECT FROM app.dynamic_commander_input i WHERE i.parent=parent.id
    AND i.release_id=successor AND i.current_release AND i.admitted_until IS NULL);
  ASSERT approved = app.register_dynamic_commander_release(parent.id,parent.evidence_ref,parent.kernel_ref,
    parent.rules_ref,source_id,candidate);
  ASSERT n=(SELECT count(*) FROM app.release_card_program WHERE release_id=successor);
  BEGIN
    INSERT INTO commander_admission_probe VALUES ((candidate::jsonb->>'formatId')::uuid,parent.id);
    RAISE EXCEPTION 'Admission using a stale parent succeeded';
  EXCEPTION WHEN serialization_failure THEN
    IF SQLERRM <> 'Commander release changed, retry admission' THEN RAISE; END IF;
  END;
  INSERT INTO commander_admission_probe VALUES ((candidate::jsonb->>'formatId')::uuid,successor);
  ASSERT (SELECT count(*) FROM commander_admission_probe)=1;
  RAISE NOTICE 'Checked % programs and transaction rollback', n;
END $$;
ROLLBACK;
