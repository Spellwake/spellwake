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
  -- Simulate the prior schema. A v110 release must be usable without writing a receipt.
  DELETE FROM app.dynamic_release_boot WHERE release_id=successor;
  IF app.read_registered_dynamic_release_pin('constructed',successor,pin,parent,h,h,h,h,legality,NULL)->>'pin'
      IS DISTINCT FROM pin THEN RAISE EXCEPTION 'legacy constructed miss'; END IF;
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
  DELETE FROM app.release_standard_admission WHERE release_id=second;
  IF app.read_registered_dynamic_release_pin('constructed',second,changed,parent,h,h,h,h,legality,NULL)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'incomplete release accepted'; END IF;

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
      IS DISTINCT FROM pin OR
    app.read_registered_dynamic_release_pin('commander',successor,pin,parent,h,h,h,h,gen_random_uuid(),fmt)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'legacy commander legality mismatch'; END IF;
  PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,
    jsonb_set(candidate,'{releaseId}',to_jsonb(second))::text);
  IF app.read_registered_dynamic_release_pin('commander',successor,pin,parent,h,h,h,h,legality,fmt)->>'pin'
      IS NOT NULL THEN RAISE EXCEPTION 'inactive commander matched'; END IF;
  PERFORM app.register_dynamic_commander_release(parent,h,h,h,h,candidate::text);
  IF NOT EXISTS (SELECT FROM app.dynamic_commander_input WHERE release_id=successor AND current_release)
    THEN RAISE EXCEPTION 'commander reactivation skipped'; END IF;

  INSERT INTO app.card_definition_revision(definition_id,revision_ref,rules_text_ref)
    VALUES(card,gen_random_uuid()::text,'fixture');
  IF app.dynamic_commander_additions(ARRAY[card]) <> '{}'::jsonb
    THEN RAISE EXCEPTION 'ambiguous revision accepted'; END IF;
END
$test$;
