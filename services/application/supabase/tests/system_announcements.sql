-- Rollback only. Run with tests/bootstrap.sql authority helpers on a seeded local database.
BEGIN;
DO $test$
DECLARE
  subjects uuid[] := ARRAY[gen_random_uuid(),gen_random_uuid()];
  players uuid[] := ARRAY[gen_random_uuid(),gen_random_uuid()];
  notice uuid;
  future_notice uuid;
  payload jsonb;
  revision uuid;
  next_revision uuid;
  cards jsonb;
  sample_name text;
  prior_count integer;
  card1 text := gen_random_uuid()::text;
  card2 text := gen_random_uuid()::text;
  sample_time timestamptz := statement_timestamp();
BEGIN
  IF has_function_privilege('authenticated','app.publish_format_membership(text,jsonb,text[],timestamptz)','execute')
    OR has_function_privilege('anon','app.publish_format_membership(text,jsonb,text[],timestamptz)','execute')
    OR has_table_privilege('authenticated','app.format_announcement_membership','SELECT,INSERT,UPDATE,DELETE') THEN
    RAISE EXCEPTION 'format snapshots are private';
  END IF;
  IF has_function_privilege('anon','app.read_my_system_announcements()','execute') OR
     has_function_privilege('authenticated','app.publish_system_announcement(text,text,text,text,text,timestamptz,timestamptz,uuid)','execute') OR
     has_function_privilege('authenticated','app.announce_legality_changes(uuid,text[])','execute') OR
     has_table_privilege('authenticated','app.system_announcement','SELECT,INSERT,UPDATE,DELETE') OR
     has_table_privilege('authenticated','app.system_announcement_seen','SELECT,INSERT,UPDATE,DELETE') THEN
    RAISE EXCEPTION 'unexpected access to private announcements';
  END IF;
  FOR i IN 1..2 LOOP
    INSERT INTO auth.users(id) VALUES(subjects[i]);
    PERFORM test_fixture.seed_auth_authority(subjects[i],gen_random_uuid());
    INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
      VALUES(players[i],subjects[i],'News'||left(md5(subjects[i]::text),12),'email_code',now(),'active');
  END LOOP;
  DELETE FROM app.system_announcement;
  SET LOCAL ROLE service_role;
  notice := app.publish_system_announcement('test-news','A title','A summary');
  IF notice IS DISTINCT FROM app.publish_system_announcement('test-news','Retry','Unchanged') THEN
    RAISE EXCEPTION 'duplicate publication';
  END IF;
  future_notice := app.publish_system_announcement('test-next','Later','Private','announcement',NULL,now()+interval '1 week');
  PERFORM app.publish_system_announcement('test-old','Old','Expired','announcement',NULL,now()-interval '1 week',now()-interval '1 day');
  PERFORM app.upsert_crucible_scheduled_release('notice-test','ban_update','Advance','Not available',NULL,
    now()+interval '1 day',now()+interval '1 week','{}',true);
  PERFORM app.upsert_crucible_scheduled_release('notice-muted','ban_update','Silent','Hidden',NULL,
    now()-interval '1 day',now()-interval '1 day','{}',false);
  RESET ROLE;
  FOR i IN 1..2 LOOP
    PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subjects[i])::text,true);
    SET LOCAL ROLE authenticated;
    payload := app.read_my_system_announcements();
    IF payload->>'accountId' IS DISTINCT FROM players[i]::text OR
       jsonb_array_length(payload->'items') <> 1 OR
       payload#>>'{items,0,title}' IS DISTINCT FROM 'A title' OR
       app.acknowledge_system_announcement(players[3-i],notice) OR
       app.acknowledge_system_announcement(players[i],future_notice) THEN
      RAISE EXCEPTION 'wrong audience, timing or ownership';
    END IF;
    IF NOT app.acknowledge_system_announcement(players[i],notice) OR
       NOT app.acknowledge_system_announcement(players[i],notice) THEN
      RAISE EXCEPTION 'acknowledgment rejected';
    END IF;
    IF app.read_my_system_announcements()->'items' IS DISTINCT FROM '[]'::jsonb THEN
      RAISE EXCEPTION 'receipt was not durable and idempotent';
    END IF;
    RESET ROLE;
  END LOOP;
  IF has_function_privilege('authenticated','app.announcement_reveal(app.system_announcement)','execute')
    OR has_function_privilege('authenticated','app.crucible_reveal_subjects(app.crucible_scheduled_release)','execute') THEN
    RAISE EXCEPTION 'reveal helpers must remain private';
  END IF;
  PERFORM app.upsert_crucible_scheduled_release('notice-art','ban_update','Cards','Details',NULL,
    now()-interval '1 day',now()+interval '1 day',
    '{"addBans":[{"cardName":"Nykthos, Shrine to Nyx","reason":"private-note"}],"removeBans":["Grief"]}',true);
  SET LOCAL ROLE authenticated;
  payload := app.read_my_system_announcements()#>'{items,0,reveal}';
  RESET ROLE;
  IF payload#>>'{items,0,name}' IS DISTINCT FROM 'Nykthos, Shrine to Nyx'
      OR payload#>>'{items,0,action}' IS DISTINCT FROM 'Banned'
      OR payload#>>'{items,0,printingId}' IS NULL
      OR payload#>>'{items,1,action}' IS DISTINCT FROM 'Now legal' OR payload::text LIKE '%private-note%' THEN
    RAISE EXCEPTION 'incorrect public ban visuals';
  END IF;
  DELETE FROM app.crucible_scheduled_release WHERE release_key='notice-art';
  PERFORM app.upsert_crucible_scheduled_release('notice-watch','watchlist_update','Review','Details',NULL,
    now()-interval '1 day',now()-interval '1 day',
    '{"addWatchlist":[{"cardName":"Thoughtseize"}],"removeWatchlist":["Grief"]}',true);
  payload := app.read_my_system_announcements()#>'{items,0,reveal,items}';
  IF payload#>>'{0,action}' IS DISTINCT FROM 'Watching' OR payload#>>'{1,action}' IS DISTINCT FROM 'Off watchlist'
     OR payload#>>'{0,printingId}' IS NULL THEN
    RAISE EXCEPTION 'watchlist lost its card statuses';
  END IF;
  DELETE FROM app.crucible_scheduled_release WHERE release_key='notice-watch';
  -- A close at update 2 dismisses the entire snapshot, including anything
  -- beyond the first page. A newer publication must remain unread.
  FOR i IN 1..12 LOOP
    PERFORM app.publish_system_announcement('batch-test-'||i,'Batch','Details','announcement',NULL,now()-i*interval '1 minute');
  END LOOP;
  payload := app.read_my_system_announcements();
  IF jsonb_array_length(payload->'items')<>10 OR jsonb_array_length(payload->'olderIds')<>2 THEN
    RAISE EXCEPTION 'incomplete announcement snapshot';
  END IF;
  notice := app.publish_system_announcement('after-snapshot','New arrival','Details');
  DECLARE
    snapshot uuid[];
  BEGIN
    SELECT array_agg(id) INTO snapshot FROM (
      SELECT (n->>'id')::uuid AS id FROM jsonb_array_elements(payload->'items') n
      UNION ALL SELECT id::uuid FROM jsonb_array_elements_text(payload->'olderIds') id
    ) all_ids;
    SET LOCAL ROLE authenticated;
    IF app.acknowledge_system_announcement_batch(players[1],snapshot)
       OR NOT app.acknowledge_system_announcement(players[2],snapshot[1])
       OR NOT app.acknowledge_system_announcement_batch(players[2],array_append(snapshot,future_notice))
       OR NOT app.acknowledge_system_announcement_batch(players[2],snapshot) THEN
      RAISE EXCEPTION 'batch ownership or retry failed';
    END IF;
    payload := app.read_my_system_announcements();
    RESET ROLE;
    IF jsonb_array_length(payload->'items')<>1 OR payload#>>'{items,0,id}' IS DISTINCT FROM notice::text
       OR EXISTS(SELECT FROM app.system_announcement_seen WHERE announcement_id=future_notice) THEN
      RAISE EXCEPTION 'batch leaked or consumed a new announcement';
    END IF;
  END;
  DELETE FROM app.system_announcement WHERE event_key LIKE 'manual:batch-test-%' OR id=notice;
  PERFORM app.cancel_crucible_scheduled_release('notice-test');
  IF EXISTS (SELECT FROM app.system_announcement WHERE event_key='crucible:notice-test') THEN
    RAISE EXCEPTION 'canceled schedule persisted';
  END IF;
  PERFORM app.upsert_crucible_scheduled_release('notice-test','season_reveal','Season','New sets',NULL,
    now()-interval '1 week',now()-interval '1 day','{"incomingSetCodes":["THS"]}',true);
  IF app.read_my_system_announcements()#>>'{items,0,title}' IS DISTINCT FROM 'Season' THEN
    RAISE EXCEPTION 'due reveal missing';
  END IF;
  PERFORM app.mark_crucible_releases_legality_synced(ARRAY['notice-test']);
  payload := app.read_my_system_announcements();
  IF payload#>>'{items,0,reveal,items,0,code}' IS DISTINCT FROM 'THS'
     OR payload#>>'{items,0,reveal,items,0,printingId}' IS NULL THEN
    RAISE EXCEPTION 'live reveal lost its set art';
  END IF;
  IF payload#>>'{items,0,kind}' IS DISTINCT FROM 'rotation' OR jsonb_array_length(payload->'items')<>1 THEN
    RAISE EXCEPTION 'expected one live rotation';
  END IF;

  -- Exercise the real chunk finalizer. The first complete import establishes a
  -- baseline. Losing 54 cards without a set exit must only announce the ban.
  DELETE FROM app.system_announcement_baseline WHERE format_id=(SELECT id FROM app.format WHERE key='standard');
  SELECT jsonb_agg(jsonb_build_object('o',oracle_ref,'s','L') ORDER BY id) INTO cards
    FROM (SELECT id,oracle_ref FROM app.card_definition WHERE oracle_ref IS NOT NULL ORDER BY id LIMIT 55) c;
  IF coalesce(jsonb_array_length(cards),0)<>55 THEN RAISE EXCEPTION 'seeded catalogue required'; END IF;
  SELECT name INTO STRICT sample_name FROM app.card_definition WHERE oracle_ref=cards#>>'{0,o}';
  INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
    VALUES ('notice-base',now()-interval '1 hour',now()) RETURNING id INTO revision;
  PERFORM app.publish_dynamic_card_legalities_chunk(revision,'notice-base',ARRAY['standard'],cards,true);
  cards := jsonb_build_array(jsonb_set(cards->0,'{s}','"B"'));
  next_revision := (app.publish_dynamic_card_legalities_chunk(NULL,'notice-next',ARRAY['standard'],cards,false)->>'legalityRevisionId')::uuid;
  IF EXISTS (SELECT FROM app.system_announcement WHERE format_key='standard') THEN
    RAISE EXCEPTION 'partial import announced';
  END IF;
  FOR i IN 1..2 LOOP
    PERFORM app.publish_dynamic_card_legalities_chunk(next_revision,'notice-next',ARRAY['standard'],'[]',true);
  END LOOP;
  IF (SELECT count(*) FROM app.system_announcement WHERE format_key='standard')<>1 OR
     NOT EXISTS (SELECT FROM app.system_announcement WHERE kind='ban_update' AND position(sample_name in summary)>0
                 AND system_announcement.subjects#>>'{0,action}'='Banned' AND system_announcement.subjects#>>'{0,name}'=sample_name) THEN
    RAISE EXCEPTION 'missing or duplicated Standard publication';
  END IF;
  SELECT count(*) INTO prior_count FROM app.system_announcement;
  PERFORM app.publish_dynamic_card_legalities_chunk(NULL,'notice-same',ARRAY['standard'],cards,true);
  IF (SELECT count(*) FROM app.system_announcement)<>prior_count THEN RAISE EXCEPTION 'unchanged import announced'; END IF;

  -- An unban is a real change. List size alone never produces a second notice.
  INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
    VALUES ('notice-unban',now()+interval '1 minute',now()) RETURNING id INTO revision;
  PERFORM app.publish_dynamic_card_legalities_chunk(revision,'notice-unban',ARRAY['standard'],
    jsonb_set(cards,'{0,s}','"L"'),true);
  IF NOT EXISTS (SELECT FROM app.system_announcement WHERE summary LIKE 'Now legal%' AND position(sample_name in summary)>0)
    THEN RAISE EXCEPTION 'unban missing'; END IF;
  SELECT coalesce((SELECT game_changer_count FROM app.commander_bracket_manifest
                   ORDER BY published_at DESC,id DESC LIMIT 1),0) INTO prior_count;
  FOR i IN 0..1 LOOP
    PERFORM app.publish_commander_bracket_manifest(
      'sha256:'||repeat(md5(gen_random_uuid()::text),2),'{}','{}','{}','[]',prior_count+i,now(),now(),
      (SELECT permanent_fast_mana_card_names FROM app.commander_bracket_manifest ORDER BY published_at DESC,id DESC LIMIT 1)
    );
  END LOOP;
  IF EXISTS (SELECT FROM app.system_announcement WHERE format_key='commander') THEN
    RAISE EXCEPTION 'count-only update announced';
  END IF;

  DELETE FROM app.format_announcement_membership;
  SET LOCAL ROLE service_role;
  PERFORM app.publish_format_membership('commander',jsonb_build_object(card1,'First'),'{}',sample_time);
  PERFORM app.publish_format_membership('commander',jsonb_build_object(card1,'Renamed'),'{}',sample_time+interval '1 second');
  PERFORM app.publish_format_membership('commander',jsonb_build_object(card2,'Second'),'{}',sample_time+interval '2 seconds');
  PERFORM app.publish_format_membership('commander',jsonb_build_object(card1,'First'),'{}',sample_time);
  PERFORM app.publish_format_membership('commander',jsonb_build_object(card2,'Second'),'{}',sample_time+interval '3 seconds');
  RESET ROLE;
  IF (SELECT count(*) FROM app.system_announcement WHERE format_key='commander')<>1 OR
    NOT EXISTS (SELECT FROM app.system_announcement WHERE summary=E'Added — Second\nRemoved — Renamed'
      AND system_announcement.subjects#>>'{0,oracle}'='scryfall:oracle:'||card2 AND system_announcement.subjects#>>'{1,action}'='Removed') THEN
    RAISE EXCEPTION 'incorrect same-size Commander diff';
  END IF;
  PERFORM app.publish_format_membership('commander',jsonb_build_object(card1,'First'),'{}',sample_time+interval '4 seconds');
  IF (SELECT count(*) FROM app.system_announcement WHERE format_key='commander')<>2 THEN
    RAISE EXCEPTION 'reversion to a previous list missed';
  END IF;

  PERFORM app.publish_format_membership('standard','{"WOE":"Eldraine","FDN":"Foundations"}','{}',sample_time);
  -- Missing row and newly added set without an explicit departure.
  PERFORM app.publish_format_membership('standard','{"FDN":"Foundations","BLB":"Bloomburrow"}','{}',sample_time+interval '1 day');
  IF EXISTS (SELECT FROM app.system_announcement WHERE format_key='standard' AND kind='rotation') THEN
    RAISE EXCEPTION 'unconfirmed Standard exit';
  END IF;
  FOR i IN 2..3 LOOP
    PERFORM app.publish_format_membership('standard','{"FDN":"Foundations","BLB":"Bloomburrow"}',
      ARRAY['WOE'],sample_time+i*interval '1 day');
  END LOOP;
  IF (SELECT count(*) FROM app.system_announcement WHERE format_key='standard' AND kind='rotation')<>1
    OR NOT EXISTS (SELECT FROM app.system_announcement WHERE summary='Rotated out — Eldraine' AND system_announcement.subjects#>>'{0,code}'='WOE') THEN
    RAISE EXCEPTION 'confirmed Standard rotation missing or repeated';
  END IF;

  -- The earlier scheduled reveal owns the first transition. A later unscheduled
  -- one-for-one set swap is independent of the number of departing cards.
  SELECT count(*) INTO prior_count FROM app.system_announcement WHERE format_key='crucible';
  PERFORM app.publish_format_membership('crucible','{"AAA":"AAA","BBB":"BBB"}','{}',sample_time-interval '2 days');
  PERFORM app.publish_format_membership('crucible','{"BBB":"BBB","CCC":"CCC"}','{}',sample_time);
  PERFORM app.publish_format_membership('crucible','{"CCC":"CCC","DDD":"DDD"}','{}',sample_time+interval '1 second');
  IF (SELECT count(*) FROM app.system_announcement WHERE format_key='crucible')<>prior_count+1 OR
    NOT EXISTS (SELECT FROM app.system_announcement WHERE summary=E'Rotated out — BBB\nRotated in — DDD') THEN
    RAISE EXCEPTION 'Crucible deduplication or membership mismatch';
  END IF;

  SELECT app.announcement_reveal(a) INTO payload FROM app.system_announcement a
    WHERE event_key='effective:notice-test';
  IF payload#>>'{items,0,code}' IS DISTINCT FROM 'AAA' OR payload#>>'{items,1,code}' IS DISTINCT FROM 'CCC' THEN
    RAISE EXCEPTION 'effective season did not pick up the observed rotation';
  END IF;

  -- Also exercise the production fast publisher. The tiny unban revision
  -- above is the latest base, so this does not copy the full live catalogue.
  DELETE FROM app.format_announcement_membership WHERE format_key='crucible';
  PERFORM app.publish_format_membership('crucible','{"THS":"THS","BNG":"BNG"}','{}',sample_time-interval '1 hour');
  PERFORM app.publish_crucible_legality('notice-fast',ARRAY['THS','JOU'],'{}');
  IF NOT EXISTS (SELECT FROM app.system_announcement WHERE format_key='crucible'
                 AND summary=E'Rotated out — BNG\nRotated in — JOU') THEN
    RAISE EXCEPTION 'fast publisher did not observe set swap';
  END IF;
END $test$;

DO $vote$
DECLARE
  season_id uuid;
  starts timestamp := date_trunc('quarter',clock_timestamp() AT TIME ZONE 'UTC') + interval '6 months';
  receipt uuid;
  payload jsonb;
BEGIN
  DELETE FROM app.system_announcement;
  IF has_function_privilege('authenticated','app.announce_supply_vote()','execute') THEN
    RAISE EXCEPTION 'supply announcement publisher must be private';
  END IF;
  INSERT INTO app.season(year,quarter,start_at,end_at,policy_ref,state)
    VALUES(extract(year FROM starts),extract(quarter FROM starts),starts AT TIME ZONE 'UTC',
      (starts+interval '3 months') AT TIME ZONE 'UTC','fixture','planned')
    RETURNING id INTO season_id;
  INSERT INTO app.command_receipt(principal_key,scope,target_ref,request_ref,payload_hash,state,result_ref)
    VALUES('supply-season:'||season_id,'supply_ballot_open_v1',season_id::text,'initial',
      app.auth_json_hash('{}'),'pending','') RETURNING id INTO receipt;
  IF EXISTS(SELECT FROM app.system_announcement) THEN RAISE EXCEPTION 'ballot announced before acceptance'; END IF;
  PERFORM app.finish_account_command(receipt,true,jsonb_build_object('resourceId',season_id));
  payload := app.read_my_system_announcements();
  IF jsonb_array_length(payload->'items') IS DISTINCT FROM 1
    OR payload#>>'{items,0,kind}' IS DISTINCT FROM 'supply_vote'
    OR (payload#>>'{items,0,closesAt}')::timestamptz IS DISTINCT FROM
        (starts AT TIME ZONE 'UTC') - interval '168 hours' THEN
    RAISE EXCEPTION 'incorrect supply announcement';
  END IF;
  INSERT INTO app.command_receipt(principal_key,scope,target_ref,request_ref,payload_hash,state,result_ref)
    VALUES('supply-season:'||season_id,'supply_ballot_result_v1',season_id::text,'initial',
      app.auth_json_hash('{}'),'pending','') RETURNING id INTO receipt;
  PERFORM app.finish_account_command(receipt,true,jsonb_build_object('resourceId',season_id));
  IF EXISTS(SELECT FROM app.system_announcement WHERE expires_at>clock_timestamp()) THEN
    RAISE EXCEPTION 'closed vote still announced';
  END IF;
END $vote$;
ROLLBACK;
