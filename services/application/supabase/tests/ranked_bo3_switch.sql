-- Rollback-only integration test on seeded local Supabase with the authority
-- helpers from tests/bootstrap.sql installed in this transaction.
BEGIN;
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  session_key uuid := gen_random_uuid();
  player uuid := gen_random_uuid();
  request_key uuid := gen_random_uuid();
  source app.deck;
  deck_key uuid;
  revision uuid;
  one_id uuid;
  three_id uuid;
  one_choice jsonb;
  three_choice jsonb;
  alternatives jsonb;
  accepted jsonb;
  result jsonb;
  mixed jsonb := '{"configurations":[{"key":"standard-ranked-bo3"},{"key":"standard-ranked-bo1"}]}';
BEGIN
  IF has_table_privilege('authenticated','app.ranked_matchmaking_policy','UPDATE')
    OR has_table_privilege('anon','app.ranked_matchmaking_policy','UPDATE')
    OR has_function_privilege('authenticated','app.available_matchmaking_config(jsonb)','EXECUTE')
  THEN RAISE EXCEPTION 'Player access to operator policy'; END IF;

  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,session_key);
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(player,subject,'Bo3'||left(md5(subject::text),12),'email_code',now(),'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  SELECT d.* INTO STRICT source FROM app.deck d JOIN app.format f ON f.id=d.format_id
    WHERE f.key='standard' AND d.source_kind='system_pool' AND d.current_revision_id IS NOT NULL
    ORDER BY d.id LIMIT 1;
  INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
    VALUES(player,'account','collection',source.format_id,source.name,source.back_id,source.sleeve_id,source.dice_id)
    RETURNING id INTO deck_key;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(deck_key,1,now()) RETURNING id INTO revision;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision,definition_id,printing_id,section,quantity FROM app.deck_entry WHERE revision_id=source.current_revision_id;
  UPDATE app.deck_revision SET sealed_at=now() WHERE id=revision;
  UPDATE app.deck SET current_revision_id=revision WHERE id=deck_key;

  SELECT id INTO STRICT one_id FROM app.table_profile_revision WHERE revision_ref='standard-ranked-bo1-v1';
  SELECT id INTO STRICT three_id FROM app.table_profile_revision WHERE revision_ref='standard-ranked-bo3-v1';
  one_choice := jsonb_build_object('profileId',one_id,'configurationKey','standard-ranked-bo1',
                                   'maximumAiSeats','0','maximumSponsoredAiSeats','0');
  three_choice := one_choice || jsonb_build_object('profileId',three_id,'configurationKey','standard-ranked-bo3');
  alternatives := jsonb_build_array(jsonb_build_object('deckRevisionId',revision,'choices',jsonb_build_array(three_choice)));

  UPDATE app.ranked_matchmaking_policy SET ranked_bo3_enabled=false;
  result := app.read_table_profiles(NULL,100);
  IF NOT (result->'data'->'items' @> jsonb_build_array(jsonb_build_object('id',three_id,'hasMatchmaking',false)))
    OR app.read_table_profile_configurations(three_id,NULL,100)->>'status' IS DISTINCT FROM 'fail'
    OR app.read_table_profile_configurations(one_id,NULL,100)#>>'{data,items,0,structure}' IS DISTINCT FROM 'bo1'
    OR app.available_matchmaking_config(mixed) IS DISTINCT FROM '{"configurations":[{"key":"standard-ranked-bo1"}]}'::jsonb
  THEN RAISE EXCEPTION 'Incorrect disabled discovery'; END IF;

  result := app.enqueue_matchmaking_command(subject,session_key,gen_random_uuid(),'collection',true,alternatives);
  IF result#>>'{data,choice}' IS DISTINCT FROM 'unsupported format, profile or AI allowance'
  THEN RAISE EXCEPTION 'Stale request was not rejected %',result; END IF;
  result := app.enqueue_matchmaking_intent(player,'collection',true,
    jsonb_set(alternatives,'{0,choices}',jsonb_build_array(one_choice,three_choice)),gen_random_uuid());
  IF result#>>'{data,choice}' IS DISTINCT FROM 'unsupported format, profile or AI allowance'
    OR EXISTS(SELECT 1 FROM app.queue_entry WHERE account_id=player)
  THEN RAISE EXCEPTION 'Mixed request must fail atomically %',result; END IF;

  UPDATE app.ranked_matchmaking_policy SET ranked_bo3_enabled=true;
  IF app.read_table_profile_configurations(three_id,NULL,100)#>>'{data,items,0,structure}' IS DISTINCT FROM 'bo3'
    OR app.available_matchmaking_config(mixed) IS DISTINCT FROM mixed
  THEN RAISE EXCEPTION 'Missing enabled BO3 profile'; END IF;
  accepted := app.enqueue_matchmaking_command(subject,session_key,request_key,'collection',true,alternatives);
  IF accepted->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Enabled enqueue failed %',accepted; END IF;

  UPDATE app.ranked_matchmaking_policy SET ranked_bo3_enabled=false;
  IF app.enqueue_matchmaking_command(subject,session_key,request_key,'collection',true,alternatives) IS DISTINCT FROM accepted
    OR (SELECT count(*) FROM app.queue_entry WHERE account_id=player AND state='queued') <> 1
  THEN RAISE EXCEPTION 'Accepted search or receipt changed'; END IF;
  result := app.cancel_matchmaking(player,(accepted#>>'{data,resourceId}')::uuid,gen_random_uuid());
  IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Existing search cannot cancel %',result; END IF;
  result := app.enqueue_matchmaking_intent(player,'collection',true,
    jsonb_set(alternatives,'{0,choices}',jsonb_build_array(one_choice)),gen_random_uuid());
  IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Disabled BO3 prevented BO1 %',result; END IF;
END $test$;
ROLLBACK;
