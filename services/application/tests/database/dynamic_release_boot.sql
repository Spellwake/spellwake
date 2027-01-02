CREATE TEMP TABLE boot_admission(format_id uuid, accepted_release_id uuid) ON COMMIT DROP;
CREATE TRIGGER boot_admission_check BEFORE INSERT ON boot_admission
  FOR EACH ROW EXECUTE FUNCTION app.guard_dynamic_commander_cutover();

DO $test$
DECLARE
  parent uuid := gen_random_uuid();
  card uuid := gen_random_uuid();
  revision uuid := gen_random_uuid();
  printing uuid := gen_random_uuid();
  card_set uuid := gen_random_uuid();
  profile uuid := gen_random_uuid();
  legality uuid := gen_random_uuid();
  fmt uuid := (SELECT id FROM app.format WHERE key='commander');
  h text := 'sha256:' || repeat('a',64);
  other text := 'sha256:' || repeat('b',64);
  successor uuid := app.legacy_dynamic_release_id('constructed',parent,h,h,h,h,legality);
  second uuid := gen_random_uuid();
  pin text;
  changed text;
  candidate jsonb;
  probe jsonb;
  program text;
  worker uuid := gen_random_uuid();
  owner_id uuid := gen_random_uuid();
  extra_card uuid := gen_random_uuid();
  extra_revision uuid := gen_random_uuid();
  partial_id uuid;
  bad_candidate jsonb;
  bad_pin text;
  issue text;
  grace_end timestamptz;
  blue_epoch uuid;
  green_epoch uuid;
  restored_epoch uuid;
  boot jsonb;
  upgrade uuid := gen_random_uuid();
  cutover_start timestamptz;
BEGIN
  INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
    VALUES(parent,parent::text,h,h,h,h);
  INSERT INTO app.card_definition(id,oracle_ref,name) VALUES(card,'scryfall:oracle:'||card,'Boot');
  INSERT INTO app.card_definition_revision(id,definition_id,revision_ref,rules_text_ref)
    VALUES(revision,card,revision::text,'fixture');
  INSERT INTO app.release_card_program(release_id,definition_revision_id,program_ref)
    VALUES(parent,revision,h);
  INSERT INTO app.card_set(id,external_set_ref,name) VALUES(card_set,card_set::text,'Boot');
  INSERT INTO app.printing(id,definition_id,set_id,external_printing_ref,rarity,finish,image_ref)
    VALUES(printing,card,card_set,printing::text,'rare','nonfoil','fixture');
  INSERT INTO app.legality_revision(id,source_ref,effective_at,imported_at)
    VALUES(legality,legality::text,now(),now());
  INSERT INTO app.table_profile_revision(id,key,revision_ref,rules_ref,minimum_seats,seat_capacity,admission_qualification_ref)
    VALUES(profile,'commander_ffa',profile::text,'rules',2,4,h);

  IF app.dynamic_commander_additions(ARRAY[card]) IS DISTINCT FROM
      jsonb_build_object(card::text,jsonb_build_object('definitionRevisionId',revision,'printingId',printing))
    OR app.dynamic_commander_additions(ARRAY[card,card]) <> '{}'::jsonb
  THEN RAISE EXCEPTION 'unexpected addition binding'; END IF;

  candidate := jsonb_build_object('schema','spellwake-accepted-constructed-v2',
    'releaseId',successor,'legalityRevisionId',legality,
    'cards',jsonb_build_array(jsonb_build_object('definitionRevisionId',revision,
      'oracleId',card,'program',h,'standardLegal',true)));
  pin := app.register_dynamic_constructed_release(parent,h,h,h,h,candidate::text);
  IF app.read_registered_dynamic_release_pin('constructed',successor,pin,parent,h,h,h,h,legality,NULL)->>'pin'
      IS DISTINCT FROM pin THEN RAISE EXCEPTION 'constructed miss'; END IF;
  IF app.read_registered_dynamic_release_pin('constructed',successor,pin,parent,h,h,h,h,gen_random_uuid(),NULL)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'wrong legality accepted'; END IF;
  -- Legacy releases require one full validation, even when the original seed matches.
  DELETE FROM app.dynamic_release_boot WHERE release_id=successor;
  IF app.read_registered_dynamic_release_pin('constructed',successor,pin,parent,h,h,h,h,legality,NULL)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'unverified legacy Constructed hit'; END IF;
  changed := app.register_dynamic_constructed_release(parent,h,h,h,h,candidate::text);
  IF changed IS DISTINCT FROM pin OR NOT EXISTS (SELECT FROM app.dynamic_release_boot WHERE release_id=successor AND program_count=1
         AND admission_digest=sha256(convert_to(ARRAY[card]::text,'UTF8')))
  THEN RAISE EXCEPTION 'legacy Constructed validation failed'; END IF;

  INSERT INTO app.card_definition(id,oracle_ref,name) VALUES(extra_card,'scryfall:oracle:'||extra_card,'Extra');
  INSERT INTO app.card_definition_revision(id,definition_id,revision_ref,rules_text_ref)
    VALUES(extra_revision,extra_card,extra_revision::text,'fixture');
  BEGIN
    INSERT INTO app.release_card_program(release_id,definition_revision_id,program_ref)
      VALUES(successor,extra_revision,h);
    RAISE EXCEPTION 'completed release accepted new program';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM <> 'Completed release programs are immutable' THEN RAISE; END IF;
  END;
  FOREACH issue IN ARRAY ARRAY['short','wrong_program','drift','missing'] LOOP
    bad_candidate := jsonb_set(candidate,'{legalityRevisionId}',to_jsonb(gen_random_uuid()));
    partial_id := app.legacy_dynamic_release_id('constructed',parent,h,h,h,h,
      (bad_candidate->>'legalityRevisionId')::uuid);
    bad_candidate := jsonb_set(bad_candidate,'{releaseId}',to_jsonb(partial_id));
    IF issue='short' THEN
      bad_candidate := jsonb_set(bad_candidate,'{cards,1}',jsonb_build_object('definitionRevisionId',extra_revision,
        'oracleId',extra_card,'program',h,'standardLegal',false));
    END IF;
    bad_pin := 'sha256:' || encode(sha256(convert_to(bad_candidate::text,'UTF8')),'hex');
    INSERT INTO app.qualified_release(id,release_ref,kernel_ref,rules_ref,program_manifest_ref,evidence_ref)
      VALUES(partial_id,'dynamic-constructed-'||partial_id,h,h,h,bad_pin);
    INSERT INTO app.release_card_program(release_id,definition_revision_id,program_ref)
      VALUES(partial_id,revision,CASE WHEN issue='wrong_program' THEN other ELSE h END);
    IF issue<>'missing' THEN
      INSERT INTO app.release_standard_admission(release_id,definition_ids)
        VALUES(partial_id,CASE WHEN issue='drift' THEN ARRAY[]::uuid[] ELSE ARRAY[card] END);
    END IF;
    IF app.read_registered_dynamic_release_pin('constructed',partial_id,bad_pin,parent,h,h,h,h,
      (bad_candidate->>'legalityRevisionId')::uuid,NULL)->>'pin' IS NOT NULL
    THEN RAISE EXCEPTION 'partial hit: %',issue; END IF;
    BEGIN
      PERFORM app.register_dynamic_constructed_release(parent,h,h,h,h,bad_candidate::text);
      RAISE EXCEPTION 'blessed partial release: %',issue;
    EXCEPTION WHEN raise_exception THEN
      IF SQLERRM NOT IN ('Incomplete Constructed release','Incomplete Standard admission') THEN RAISE; END IF;
    END;
    IF EXISTS (SELECT FROM app.dynamic_release_boot b WHERE release_id=partial_id AND b.pin IS NOT NULL)
    THEN RAISE EXCEPTION 'invalid completion: %',issue; END IF;
  END LOOP;
  IF EXISTS (
    SELECT FROM (VALUES
      (other,h,h,h,legality), (h,other,h,h,legality), (h,h,other,h,legality),
      (h,h,h,other,legality), (h,h,h,h,gen_random_uuid())
    ) AS bad(e,k,r,s,l)
    WHERE app.read_registered_dynamic_release_pin('constructed',successor,pin,parent,e,k,r,s,l,NULL)->>'pin'
      IS NOT NULL
  ) THEN RAISE EXCEPTION 'mismatched release accepted'; END IF;
  changed := 'sha256:' || encode(sha256(convert_to(
    jsonb_set(candidate,'{legalityRevisionId}',to_jsonb(gen_random_uuid()))::text,'UTF8')),'hex');
  IF app.read_registered_dynamic_release_pin('constructed',successor,changed,parent,h,h,h,h,legality,NULL)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'changed manifest matched'; END IF;
  candidate := jsonb_set(candidate,'{cards,0,standardLegal}','false');
  changed := 'sha256:' || encode(sha256(convert_to(candidate::text,'UTF8')),'hex');
  probe := app.read_registered_dynamic_release_pin('constructed',successor,changed,parent,h,h,h,h,legality,NULL);
  IF probe->>'pin' IS NOT NULL OR NOT (probe->>'conflict')::boolean
    THEN RAISE EXCEPTION 'changed card matched'; END IF;
  candidate := jsonb_set(candidate,'{releaseId}',to_jsonb(second));
  changed := app.register_dynamic_constructed_release(parent,h,h,h,h,candidate::text);
  IF changed=pin OR NOT EXISTS (SELECT FROM app.release_standard_admission
    WHERE release_id=second AND definition_ids=ARRAY[]::uuid[])
    THEN RAISE EXCEPTION 'changed card did not register'; END IF;
  -- Changing only the rules digest in the seed must also force publication.
  candidate := jsonb_set(candidate,'{releaseId}',to_jsonb(gen_random_uuid()));
  pin := app.register_dynamic_constructed_release(parent,h,h,other,h,candidate::text);
  IF pin=changed OR app.read_registered_dynamic_release_pin('constructed',
      (candidate->>'releaseId')::uuid,pin,parent,h,h,other,h,legality,NULL)->>'pin' IS DISTINCT FROM pin
    THEN RAISE EXCEPTION 'rules change did not register'; END IF;
  BEGIN
    UPDATE app.release_standard_admission SET definition_ids=ARRAY[card] WHERE release_id=second;
    RAISE EXCEPTION 'changed Standard admission';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
  BEGIN
    DELETE FROM app.release_standard_admission WHERE release_id=second;
    RAISE EXCEPTION 'removed Standard admission';
  EXCEPTION WHEN check_violation THEN NULL;
  END;

  successor := app.legacy_dynamic_release_id('commander',parent,h,h,h,h,legality);
  second := gen_random_uuid();
  program := 'sha256:' || encode(sha256(convert_to(
    'spellwake-commander-release-program-v1/'||h||'/'||card,'UTF8')),'hex');
  candidate := jsonb_build_object('schema','spellwake-accepted-commander-v1','releaseId',successor,
    'legalityRevisionId',legality,'formatId',fmt,'profileId',profile,'profileQualification',h,
    'vocabulary',jsonb_build_object('rules_sha256',substr(h,8),'members','[]'::jsonb,
      'rules_revision','CR-20261201')::text,
    'cards',jsonb_build_object(card::text,jsonb_build_object('definitionRevisionId',revision,
      'printingId',printing,'program',program)));
  pin := app.register_dynamic_commander_release(parent,h,h,h,h,candidate::text);
  IF app.read_registered_dynamic_release_pin('commander',successor,pin,parent,h,h,h,h,legality,fmt)->>'pin'
      IS DISTINCT FROM pin OR
    app.read_registered_dynamic_release_pin('commander',successor,pin,parent,h,h,other,h,legality,fmt)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'commander evidence mismatch'; END IF;
  DELETE FROM app.dynamic_release_boot WHERE release_id=successor;
  IF app.read_registered_dynamic_release_pin('commander',successor,pin,parent,h,h,h,h,legality,fmt)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'unverified legacy Commander hit'; END IF;
  PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,candidate::text);
  BEGIN
    UPDATE app.dynamic_commander_input SET vocabulary='{}' WHERE release_id=successor;
    RAISE EXCEPTION 'changed Commander admission';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
  -- A reclaimed worker can neither renew nor publish, even with a valid body.
  IF NOT app.claim_dynamic_release_upload(second,worker) THEN RAISE EXCEPTION 'initial lease failed'; END IF;
  UPDATE app.dynamic_release_boot SET expires_at=clock_timestamp() WHERE release_id=second;
  IF NOT app.claim_dynamic_release_upload(second,owner_id) OR app.renew_dynamic_release_upload(second,worker)
    THEN RAISE EXCEPTION 'lease takeover failed'; END IF;
  bad_candidate := jsonb_set(candidate,'{releaseId}',to_jsonb(second));
  BEGIN
    PERFORM app.register_leased_dynamic_release('commander',second,worker,parent,h,h,h,h,bad_candidate::text);
    RAISE EXCEPTION 'stale worker registered';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Stale dynamic upload lease' THEN RAISE; END IF;
  END;
  changed := app.register_leased_dynamic_release('commander',second,owner_id,parent,h,h,h,h,bad_candidate::text);
  -- Simulate green failing during subsequent Constructed startup. Exercise
  -- the actual match admission trigger against both generations before cutover.
  BEGIN
    PERFORM app.register_dynamic_constructed_release(parent,h,h,h,h,'{}');
    RAISE EXCEPTION 'invalid Constructed startup succeeded';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Invalid dynamic release identity' THEN RAISE; END IF;
  END;
  INSERT INTO boot_admission VALUES(fmt,successor);
  BEGIN
    INSERT INTO boot_admission VALUES(fmt,second);
    RAISE EXCEPTION 'unready green release admitted';
  EXCEPTION WHEN serialization_failure THEN NULL;
  END;
  probe := app.read_registered_dynamic_release_pin('commander',second,changed,parent,h,h,h,h,legality,fmt);
  IF probe->>'pin' IS DISTINCT FROM changed OR NOT (probe->>'pending')::boolean
    THEN RAISE EXCEPTION 'peer cannot finish green startup'; END IF;
  -- Blue starts compiling with this vocabulary and generation. Its first
  -- pin probe will run only after Green promotes below.
  boot := app.read_dynamic_commander_boot(parent);
  blue_epoch := (boot#>>'{current,epoch}')::uuid;
  IF boot->'rules' IS DISTINCT FROM app.dynamic_commander_input_for_boot(parent)
      OR boot#>>'{rules,vocabulary}' IS DISTINCT FROM candidate->>'vocabulary'
      OR (boot#>>'{current,release}')::uuid IS DISTINCT FROM successor OR blue_epoch IS NULL
    THEN RAISE EXCEPTION 'missing Blue generation'; END IF;
  -- Green #1 finishes while Green #2 fails its remaining preparation.
  -- Fly can still send Blue new matches throughout this window.
  cutover_start := clock_timestamp();
  PERFORM app.activate_dynamic_commander_release(second,changed,successor,blue_epoch);
  SELECT admitted_until INTO STRICT grace_end FROM app.dynamic_commander_input
    WHERE release_id=successor AND NOT current_release;
  IF grace_end IS NULL OR grace_end<cutover_start+interval '15 minutes'
      OR grace_end>clock_timestamp()+interval '15 minutes'
  THEN RAISE EXCEPTION 'invalid Blue grace window'; END IF;
  BEGIN
    PERFORM app.register_dynamic_constructed_release(parent,h,h,h,h,'{}');
    RAISE EXCEPTION 'Green #2 unexpectedly ready';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Invalid dynamic release identity' THEN RAISE; END IF;
  END;
  INSERT INTO boot_admission VALUES(fmt,successor),(fmt,second);
  probe := app.read_registered_dynamic_release_pin('commander',successor,pin,parent,h,h,h,h,legality,fmt);
  IF probe->>'pin' IS DISTINCT FROM pin OR (probe->>'pending')::boolean
    THEN RAISE EXCEPTION 'displaced warm Blue no longer admitted'; END IF;
  green_epoch := (probe#>>'{current,epoch}')::uuid;
  IF (probe#>>'{current,release}')::uuid IS DISTINCT FROM second OR green_epoch IS NULL
    THEN RAISE EXCEPTION 'missing Green generation'; END IF;
  -- Repeating the cutover or completing an old Blue boot cannot extend grace.
  PERFORM app.activate_dynamic_commander_release(second,changed,successor,blue_epoch);
  BEGIN
    PERFORM app.activate_dynamic_commander_release(successor,pin,
      (boot#>>'{current,release}')::uuid,blue_epoch,true);
    RAISE EXCEPTION 'stale Blue worker reversed Green';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Stale Commander activation' THEN RAISE; END IF;
  END;
  -- Even a fresh autoscale boot that observed Green cannot roll back by
  -- default. A v110 restart carries no intent or predecessor at all.
  BEGIN
    PERFORM app.activate_dynamic_commander_release(successor,pin,second,green_epoch);
    RAISE EXCEPTION 'ordinary Blue wake reversed Green';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Commander rollback requires explicit intent' THEN RAISE; END IF;
  END;
  BEGIN
    PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,candidate::text);
    RAISE EXCEPTION 'legacy restart reversed Green';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Legacy Commander cutover requires explicit activation' THEN RAISE; END IF;
  END;
  IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=successor
      AND NOT current_release AND admitted_until=grace_end)
    OR NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=second
      AND current_release AND admitted_until IS NULL AND activation_epoch=green_epoch)
  THEN RAISE EXCEPTION 'cutover retried or reversed'; END IF;
  BEGIN
    bad_candidate := jsonb_set(candidate,'{releaseId}',to_jsonb(gen_random_uuid()));
    bad_candidate := jsonb_set(bad_candidate,'{vocabulary}',
      to_jsonb(replace(candidate->>'vocabulary','CR-20261201','CR-20251101')));
    PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,bad_candidate::text);
    RAISE EXCEPTION 'overlap allowed a rules regression';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Commander rules regression' THEN RAISE; END IF;
  END;
  -- Explicit deployment intent with the correct boot snapshot restores
  -- persistent Blue admission. Only then may the legacy binary restart.
  PERFORM app.activate_dynamic_commander_release(successor,pin,second,green_epoch,true);
  SELECT activation_epoch INTO STRICT restored_epoch FROM app.dynamic_commander_input
    WHERE release_id=successor AND current_release AND admitted_until IS NULL;
  SELECT admitted_until INTO STRICT grace_end FROM app.dynamic_commander_input
    WHERE release_id=second AND NOT current_release;
  IF restored_epoch IS NULL OR restored_epoch=blue_epoch OR grace_end IS NULL
      OR grace_end<=clock_timestamp() OR grace_end>clock_timestamp()+interval '15 minutes'
    THEN RAISE EXCEPTION 'invalid rollback generation'; END IF;
  INSERT INTO boot_admission VALUES(fmt,successor),(fmt,second);
  PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,candidate::text);
  PERFORM app.activate_dynamic_commander_release(successor,pin,second,green_epoch,true);
  BEGIN
    PERFORM app.activate_dynamic_commander_release(second,changed,successor,blue_epoch,true);
    RAISE EXCEPTION 'old Blue epoch accepted';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Stale Commander activation' THEN RAISE; END IF;
  END;
  IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=second
      AND NOT current_release AND admitted_until=grace_end)
    THEN RAISE EXCEPTION 'retry changed Green grace'; END IF;
  UPDATE app.dynamic_commander_input SET admitted_until=statement_timestamp()-interval '1 second'
    WHERE release_id=second AND NOT current_release;
  IF app.read_registered_dynamic_release_pin('commander',second,changed,parent,h,h,h,h,legality,fmt)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'expired Green matched'; END IF;
  BEGIN
    INSERT INTO boot_admission VALUES(fmt,second);
    RAISE EXCEPTION 'expired Green admitted';
  EXCEPTION WHEN serialization_failure THEN NULL;
  END;
  BEGIN
    PERFORM app.activate_dynamic_commander_release(second,changed,successor,restored_epoch,true);
    RAISE EXCEPTION 'expired Green reactivated without validation';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Stale Commander activation' THEN RAISE; END IF;
  END;
  INSERT INTO boot_admission VALUES(fmt,successor);
  IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=successor
      AND current_release AND admitted_until IS NULL AND activation_epoch=restored_epoch)
    THEN RAISE EXCEPTION 'rollback failed to persist'; END IF;

  -- A miss after expiry must not turn an old generation into a new release.
  bad_candidate := jsonb_set(candidate,'{releaseId}',to_jsonb(second));
  BEGIN
    PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,bad_candidate::text);
    RAISE EXCEPTION 'legacy full upload reversed Blue';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Legacy Commander cutover requires explicit activation' THEN RAISE; END IF;
  END;
  IF NOT app.claim_dynamic_release_upload(second,worker) THEN RAISE EXCEPTION 'restage lease failed'; END IF;
  PERFORM app.register_leased_dynamic_release('commander',second,worker,parent,h,h,h,h,bad_candidate::text);
  BEGIN
    PERFORM app.activate_dynamic_commander_release(second,changed,successor,restored_epoch,false);
    RAISE EXCEPTION 'full upload bypassed rollback intent';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Commander rollback requires explicit intent' THEN RAISE; END IF;
  END;
  PERFORM app.activate_dynamic_commander_release(second,changed,successor,restored_epoch,true);
  BEGIN
    PERFORM app.activate_dynamic_commander_release(successor,pin,second,green_epoch,true);
    RAISE EXCEPTION 'old Green epoch accepted';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Stale Commander activation' THEN RAISE; END IF;
  END;

  -- A displaced pre-migration dictionary has neither a receipt nor an epoch.
  -- Full validation is required, but cannot make it a first promotion.
  boot := app.read_dynamic_commander_boot(parent);
  BEGIN
    DELETE FROM app.dynamic_release_boot WHERE release_id=successor;
    UPDATE app.dynamic_commander_input SET activation_epoch=NULL, admitted_until=NULL
      WHERE release_id=successor AND NOT current_release;
    IF NOT app.claim_dynamic_release_upload(successor,worker) THEN RAISE EXCEPTION 'legacy lease failed'; END IF;
    PERFORM app.register_leased_dynamic_release('commander',successor,worker,parent,h,h,h,h,candidate::text);
    PERFORM app.activate_dynamic_commander_release(successor,pin,second,(boot#>>'{current,epoch}')::uuid,false);
    RAISE EXCEPTION 'unsealed dictionary bypassed rollback intent';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Commander rollback requires explicit intent' THEN RAISE; END IF;
  END;

  -- A brand-new rules upgrade needs no rollback intent. Even explicit
  -- rollback authorization cannot undo its vocabulary guarantees.
  boot := app.read_dynamic_commander_boot(parent);
  bad_candidate := jsonb_set(candidate,'{releaseId}',to_jsonb(upgrade));
  bad_candidate := jsonb_set(bad_candidate,'{vocabulary}',
    to_jsonb(replace(candidate->>'vocabulary','CR-20261201','CR-20261202')));
  IF NOT app.claim_dynamic_release_upload(upgrade,worker) THEN RAISE EXCEPTION 'upgrade lease failed'; END IF;
  bad_pin := app.register_leased_dynamic_release('commander',upgrade,worker,parent,h,h,h,h,bad_candidate::text);
  PERFORM app.activate_dynamic_commander_release(upgrade,bad_pin,second,(boot#>>'{current,epoch}')::uuid,false);
  boot := app.read_dynamic_commander_boot(parent);
  BEGIN
    PERFORM app.activate_dynamic_commander_release(successor,pin,upgrade,(boot#>>'{current,epoch}')::uuid,true);
    RAISE EXCEPTION 'explicit rollback allowed a rules regression';
  EXCEPTION WHEN raise_exception THEN
    IF SQLERRM<>'Commander rules regression' THEN RAISE; END IF;
  END;

  -- A legality refresh changes the composite release ID even when the
  -- binary is unchanged. B can displace A and advance L1 -> L2. A at L2
  -- still needs rollback intent, while a previously unseen C does not.
  DECLARE
    legality_two uuid := gen_random_uuid();
    kernel_c text := 'sha256:' || repeat('c',64);
    target_kernel text;
    target_legality uuid;
    target uuid;
    target_pin text;
    prior uuid;
    prior_epoch uuid;
    needs_rollback boolean;
  BEGIN
    INSERT INTO app.legality_revision(id,source_ref,effective_at,imported_at)
      VALUES(legality_two,legality_two::text,now(),now());
    FOR target_kernel,target_legality,needs_rollback IN VALUES
      (other,legality,false), (other,legality_two,false),
      (h,legality_two,true), (kernel_c,legality_two,false)
    LOOP
      boot := app.read_dynamic_commander_boot(parent);
      prior := (boot#>>'{current,release}')::uuid;
      prior_epoch := (boot#>>'{current,epoch}')::uuid;
      target := app.legacy_dynamic_release_id('commander',parent,h,target_kernel,h,h,target_legality);
      bad_candidate := jsonb_set(bad_candidate,'{releaseId}',to_jsonb(target));
      bad_candidate := jsonb_set(bad_candidate,'{legalityRevisionId}',to_jsonb(target_legality));
      IF NOT app.claim_dynamic_release_upload(target,worker) THEN RAISE EXCEPTION 'kernel lease failed'; END IF;
      target_pin := app.register_leased_dynamic_release('commander',target,worker,parent,
        h,target_kernel,h,h,bad_candidate::text);
      IF needs_rollback THEN
        BEGIN
          PERFORM app.activate_dynamic_commander_release(target,target_pin,prior,prior_epoch,false);
          RAISE EXCEPTION 'new legality let displaced kernel reverse the serving deployment';
        EXCEPTION WHEN raise_exception THEN
          IF SQLERRM<>'Commander rollback requires explicit intent' THEN RAISE; END IF;
        END;
        IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=prior
            AND current_release AND activation_epoch=prior_epoch AND admitted_until IS NULL)
          THEN RAISE EXCEPTION 'rejected rollback changed the serving deployment'; END IF;
      END IF;
      PERFORM app.activate_dynamic_commander_release(target,target_pin,prior,prior_epoch,needs_rollback);
      IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=target
          AND current_release AND admitted_until IS NULL)
        THEN RAISE EXCEPTION 'expected kernel promotion did not persist'; END IF;
      INSERT INTO boot_admission VALUES(fmt,target);
    END LOOP;
  END;

  INSERT INTO app.card_definition_revision(definition_id,revision_ref,rules_text_ref)
    VALUES(card,gen_random_uuid()::text,'fixture');
  IF app.dynamic_commander_additions(ARRAY[card]) <> '{}'::jsonb
    THEN RAISE EXCEPTION 'ambiguous revision accepted'; END IF;
END
$test$;
