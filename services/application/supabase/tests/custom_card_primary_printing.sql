-- Run on a migrated local database with the authority helpers in tests/bootstrap.sql.
BEGIN;
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  session_id uuid := gen_random_uuid();
  actor uuid := gen_random_uuid();
  card_id uuid;
  rev_id uuid;
  response jsonb;
  payload jsonb := jsonb_build_object('name','Studio Test','layout','normal','rarity','rare',
    'rulesSha256',repeat('a',64),'compilerRevision','test',
    'visualFrameAccents',jsonb_build_array('W'),'flavorTexts',jsonb_build_array(null),
    'facesRules','[{"name":"Studio Test","typeLine":"Creature","oracleText":"Flying"}]'::jsonb,
    'primaryPrinting','{"finish":"Original Frame Foil","frameStyle":"retro"}'::jsonb);
BEGIN
  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,session_id);
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(actor,subject,'User'||left(md5(subject::text),12),'email_code',now(),'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  response:=app.create_custom_card_command(subject,session_id,gen_random_uuid(),payload);
  IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'create %',response; END IF;
  rev_id:=(response->'data'->>'revisionId')::uuid;
  SELECT custom_card_id INTO STRICT card_id FROM app.custom_card_revision WHERE id=rev_id;
  IF (SELECT app.custom_card_revision_json(r)->'primaryPrinting' FROM app.custom_card_revision r WHERE id=rev_id)
      IS DISTINCT FROM payload->'primaryPrinting' THEN RAISE EXCEPTION 'missing original finish'; END IF;
  payload:=jsonb_set(payload,'{primaryPrinting,finish}','"Etched Foil"');
  response:=app.save_custom_card_revision_command(subject,session_id,gen_random_uuid(),card_id,rev_id,payload);
  IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'revise %',response; END IF;
  IF (SELECT app.custom_card_revision_json(r)->'primaryPrinting' FROM app.custom_card_revision r
      WHERE id=(response->'data'->>'revisionId')::uuid)
      IS DISTINCT FROM payload->'primaryPrinting' THEN RAISE EXCEPTION 'missing revised finish'; END IF;
  RAISE NOTICE 'verified custom finish revision';
END $test$;
ROLLBACK;
