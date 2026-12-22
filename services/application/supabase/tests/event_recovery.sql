-- Rollback-only test against a migrated local database with the authority
-- helpers from tests/bootstrap.sql installed in this transaction.
BEGIN;
DO $test$
DECLARE
 subject uuid := gen_random_uuid();
 host uuid := gen_random_uuid();
 profile uuid;
 fmt uuid;
 ev uuid;
 request uuid := gen_random_uuid();
 deadline timestamptz := clock_timestamp() - interval '4 seconds';
 args jsonb;
 again jsonb;
 result jsonb;
BEGIN
 IF has_function_privilege('anon','app.set_event_ai_bot_tier(uuid,uuid,text)','EXECUTE')
 OR NOT has_function_privilege('authenticated','app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)','EXECUTE')
 THEN RAISE EXCEPTION 'Unexpected bot permissions'; END IF;
 SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
 SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='commander_ffa' AND seat_capacity=4 AND matchmaking_config IS NULL;
 INSERT INTO auth.users(id) VALUES(subject);
 PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
 INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
 VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');
 INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
 table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
 VALUES('player',host,'open','Test pod','constructed','single_match',profile,fmt,4,4,true,'invite_only','lobby')
 RETURNING id INTO ev;
 INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id)
 VALUES(ev,0,'human',host);
 PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
 IF app.current_account_id() IS DISTINCT FROM host THEN RAISE EXCEPTION 'Fixture authority missing'; END IF;

 IF has_function_privilege('authenticated','app.report_event_worker()', 'EXECUTE')
   OR has_table_privilege('authenticated','app.event_write_receipt','SELECT')
   OR has_function_privilege('anon','app.execute_event_write(uuid,text,jsonb)','EXECUTE')
 THEN RAISE EXCEPTION 'unexpected service access'; END IF;
 DELETE FROM app.event_worker_lease;
 IF app.add_event_ai_bot_seat(ev,'normal')->>'status' <> 'fail' THEN RAISE EXCEPTION 'missing worker accepted'; END IF;
 PERFORM app.report_event_worker();
 IF app.add_event_ai_bot_seat(ev,'normal')->>'status' <> 'success' THEN RAISE EXCEPTION 'live worker refused'; END IF;
 UPDATE app.event_worker_lease SET seen_at=clock_timestamp()-interval '60 seconds';
 IF app.event_bots_online() OR app.add_event_ai_bot_seat(ev,'normal')->>'status' <> 'fail'
 THEN RAISE EXCEPTION 'expired worker accepted'; END IF;

 UPDATE app.event_participant SET is_ready=true WHERE event_id=ev AND account_id=host;
 UPDATE app.event SET countdown_ends_at=deadline WHERE id=ev;
 IF app.release_failed_event_ready(ev,deadline - interval '1 second')->>'status' <> 'fail'
   OR NOT EXISTS (SELECT FROM app.event_participant WHERE event_id=ev AND account_id=host AND is_ready)
 THEN RAISE EXCEPTION 'changed countdown was released'; END IF;
 IF app.release_failed_event_ready(ev,deadline)->>'status' <> 'success'
 THEN RAISE EXCEPTION 'matching countdown was not released'; END IF;
 UPDATE app.event_participant SET is_ready=true WHERE event_id=ev AND account_id=host;
 UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '2 minutes' WHERE id=ev;
 PERFORM app.reconcile_event_openings(10);
 IF EXISTS (SELECT FROM app.event WHERE id=ev AND countdown_ends_at IS NOT NULL)
 THEN RAISE EXCEPTION 'expired bot preparation was stranded'; END IF;

 args := jsonb_build_object('p_event_id',ev,'p_body','hello');
 result := app.execute_event_write(request,'send_event_chat_message',args);
 again := app.execute_event_write(request,'send_event_chat_message',args);
 IF result->>'status' IS DISTINCT FROM 'success' OR again IS DISTINCT FROM result
    OR (SELECT count(*) FROM app.event_chat_message WHERE event_id=ev AND body='hello') <> 1
 THEN RAISE EXCEPTION 'lost acknowledgement duplicated chat % %',result,again; END IF;
 IF app.execute_event_write(request,'send_event_chat_message',args || '{"p_body":"different"}')->>'status' <> 'fail'
 THEN RAISE EXCEPTION 'request identity reused for different payload'; END IF;
END $test$;
ROLLBACK;
