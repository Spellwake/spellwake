-- Rollback-only, with tests/bootstrap.sql authority helpers and seeded profiles.
BEGIN;
DO $test$
DECLARE
  subject uuid;
  player uuid;
  source app.deck;
  deck_key uuid;
  revision uuid;
  profile uuid;
  entry uuid;
  mine uuid;
  first_entry uuid;
  entries uuid[] := '{}';
  choice jsonb;
  result jsonb;
BEGIN
  IF has_function_privilege('anon','app.read_ranked_queue_timing(uuid)','EXECUTE')
     OR NOT has_function_privilege('authenticated','app.read_ranked_queue_timing(uuid)','EXECUTE')
     OR has_table_privilege('authenticated','app.queue_entry','UPDATE')
  THEN RAISE EXCEPTION 'Unexpected queue timing privileges'; END IF;

  SELECT d.* INTO STRICT source FROM app.deck d JOIN app.format f ON f.id=d.format_id
    WHERE f.key='standard' AND d.source_kind='system_pool' AND d.current_revision_id IS NOT NULL
    ORDER BY d.id LIMIT 1;
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE revision_ref='standard-ranked-bo1-v1';
  choice := jsonb_build_object('profileId',profile,'configurationKey','standard-ranked-bo1',
    'maximumAiSeats','0','maximumSponsoredAiSeats','0');
  -- Isolate the sample from previous test runs on a shared local seed.
  UPDATE app.queue_entry SET search_ended_at=NULL WHERE format_id=source.format_id AND search_ended_at IS NOT NULL;
  FOR i IN 0..20 LOOP
    subject := gen_random_uuid();
    player := gen_random_uuid();
    INSERT INTO auth.users(id) VALUES(subject);
    INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
      VALUES(player,subject,'Wait'||left(md5(subject::text),12),'email_code',now(),'active');
    INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
      VALUES(player,'account','collection',source.format_id,source.name,source.back_id,source.sleeve_id,source.dice_id)
      RETURNING id INTO deck_key;
    INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(deck_key,1,now()) RETURNING id INTO revision;
    INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
      SELECT revision,definition_id,printing_id,section,quantity FROM app.deck_entry WHERE revision_id=source.current_revision_id;
    UPDATE app.deck_revision SET sealed_at=now() WHERE id=revision;
    UPDATE app.deck SET current_revision_id=revision WHERE id=deck_key;
    result := app.enqueue_matchmaking_intent(player,'collection',true,
      jsonb_build_array(jsonb_build_object('deckRevisionId',revision,'choices',jsonb_build_array(choice))),gen_random_uuid());
    entry := (result#>>'{data,resourceId}')::uuid;
    IF entry IS NULL THEN RAISE EXCEPTION 'Could not queue %',result; END IF;
    IF i=0 THEN
      mine := entry;
      IF app.read_ranked_queue_timing(mine) IS NOT NULL THEN RAISE EXCEPTION 'Anonymous read'; END IF;
      PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
      PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
      result := app.read_ranked_queue_timing(mine);
      IF result IS DISTINCT FROM '{"elapsedSeconds":0,"estimate":null,"structure":"bo1","seats":2}'::jsonb
      THEN RAISE EXCEPTION 'Unexpected initial timing %',result; END IF;
      CONTINUE;
    END IF;
    IF app.read_ranked_queue_timing(entry) IS NOT NULL THEN RAISE EXCEPTION 'Foreign read'; END IF;
    entries := array_append(entries,entry);
    UPDATE app.queue_entry SET queued_at=statement_timestamp()-make_interval(secs=>CASE WHEN i%2=1 THEN 12 ELSE 28 END)
      WHERE id=entry;
    IF i%2=1 THEN first_entry := entry; CONTINUE; END IF;
    result := app.claim_matchmaking(jsonb_build_object('profileId',profile,'configurationKey','standard-ranked-bo1',
      'hostEntryId',first_entry,'aiSeats','[]'::jsonb,'humanSeats',jsonb_build_array(
        jsonb_build_object('queueEntryId',first_entry,'seatIndex','0'),
        jsonb_build_object('queueEntryId',entry,'seatIndex','1'))),gen_random_uuid());
    IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Claim failed %',result; END IF;
    IF i < 20 AND app.read_ranked_queue_timing(mine)->'estimate' IS DISTINCT FROM 'null'::jsonb
    THEN RAISE EXCEPTION 'Sparse sample'; END IF;
  END LOOP;
  IF app.read_ranked_queue_timing(mine)->'estimate' IS DISTINCT FROM '{"lowSeconds":10,"highSeconds":30}'::jsonb
  THEN RAISE EXCEPTION 'Incorrect matched sample %',app.read_ranked_queue_timing(mine); END IF;
  UPDATE app.queue_entry SET search_seats=4 WHERE id=entry;
  IF app.read_ranked_queue_timing(mine)->'estimate' IS DISTINCT FROM 'null'::jsonb THEN RAISE EXCEPTION 'Mixed table sizes'; END IF;
  UPDATE app.queue_entry SET search_seats=2 WHERE id=entry;
  UPDATE app.queue_entry SET queued_at=queued_at-interval '90 seconds' WHERE id=ANY(entries[1:6]);
  IF app.read_ranked_queue_timing(mine)->'estimate' IS DISTINCT FROM 'null'::jsonb THEN RAISE EXCEPTION 'Unstable sample'; END IF;
  UPDATE app.queue_entry SET queued_at=queued_at+interval '90 seconds' WHERE id=ANY(entries[1:6]);
  UPDATE app.queue_entry SET search_structure='bo3' WHERE id=entry;
  IF app.read_ranked_queue_timing(mine)->'estimate' IS DISTINCT FROM 'null'::jsonb THEN RAISE EXCEPTION 'Mixed lengths'; END IF;
  UPDATE app.queue_entry SET search_structure='bo1',queued_at=queued_at-interval '20 minutes',
    search_ended_at=search_ended_at-interval '20 minutes' WHERE id=ANY(entries);
  IF app.read_ranked_queue_timing(mine)->'estimate' IS DISTINCT FROM 'null'::jsonb THEN RAISE EXCEPTION 'Stale sample'; END IF;
  result := app.cancel_matchmaking(app.current_account_id(),mine,gen_random_uuid());
  IF result->>'status' IS DISTINCT FROM 'success' OR app.read_ranked_queue_timing(mine) IS NOT NULL
    OR NOT EXISTS (SELECT FROM app.queue_entry WHERE id=mine AND search_ended_at IS NOT NULL AND claimed_room_id IS NULL)
  THEN RAISE EXCEPTION 'Canceled queue timing %',result; END IF;
END $test$;
SET CONSTRAINTS ALL IMMEDIATE;
ROLLBACK;
