-- Rollback-only test against a migrated local database with the authority
-- helpers from tests/bootstrap.sql installed in this transaction.
BEGIN;
SELECT app.report_event_worker();
DO $test$
DECLARE
 subject uuid := gen_random_uuid();
 host uuid := gen_random_uuid();
 profile uuid;
 fmt uuid;
 ev uuid;
 first_bot uuid;
 second_bot uuid;
 result jsonb;
 today date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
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
 INSERT INTO app.ai_usage_daily(account_id,usage_day,used_matches,used_advanced_seats)
 VALUES(host,today,2,2);
 result := app.add_event_ai_bot_seat(ev,'advanced',null,null,3);
 first_bot := (result#>>'{data,participantId}')::uuid;
 IF first_bot IS NULL OR result#>>'{data,seatIndex}' IS DISTINCT FROM '3' THEN RAISE EXCEPTION 'Seat selection failed %',result; END IF;
 IF app.add_event_ai_bot_seat(ev,'normal',null,null,3)->>'status' <> 'fail' THEN RAISE EXCEPTION 'Collision accepted'; END IF;
 result := app.add_event_ai_bot_seat(ev,'advanced',null,null);
 second_bot := (result#>>'{data,participantId}')::uuid;
 IF second_bot IS NULL OR result#>>'{data,seatIndex}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'First available failed %',result; END IF;
 result:=app.set_event_ai_bot_tier(ev,first_bot,'normal');
 IF result->>'status' <> 'success'
 OR NOT EXISTS(SELECT FROM app.event_participant WHERE id=first_bot AND seat_index=3 AND ai_tier='normal')
 OR NOT EXISTS(SELECT FROM app.event_participant WHERE id=second_bot AND ai_tier='advanced')
 THEN RAISE EXCEPTION 'Tier change was not isolated %',result; END IF;
 PERFORM app.set_event_ai_bot_tier(ev,first_bot,'advanced');
 IF app.read_my_ai_quota()#>>'{data,remainingToday}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'Seating debited quota'; END IF;
 UPDATE app.ai_usage_daily SET used_matches=3,used_advanced_seats=4 WHERE account_id=host;
 IF app.add_event_ai_bot_seat(ev,'advanced')->>'status' <> 'fail' THEN RAISE EXCEPTION 'Exhausted account added Advanced'; END IF;
 IF app.add_event_ai_bot_seat(ev,'normal')->>'status' <> 'success' THEN RAISE EXCEPTION 'Basic should work'; END IF;
 result:=app.start_event(ev);
 IF result#>>'{data,aiQuota}' IS NULL OR NOT EXISTS(SELECT FROM app.event WHERE id=ev AND state='lobby')
 THEN RAISE EXCEPTION 'Start passed at zero %',result; END IF;
 PERFORM app.set_event_ai_bot_tier(ev,first_bot,'normal');
 IF EXISTS(SELECT FROM app.event_participant WHERE event_id=ev AND ai_tier='advanced')
 OR app.set_event_ai_bot_tier(ev,second_bot,'advanced')->>'status' <> 'fail'
 THEN RAISE EXCEPTION 'Basic fallback failed'; END IF;
 -- Blind hosts can check readiness and manage only their own bots, without
 -- learning any other player's identity. A guest gets neither host field.
 UPDATE app.event SET play_mode='collection', card_source='booster_draft',visibility='open' WHERE id=ev;
 UPDATE app.event_participant SET is_ready=false WHERE event_id=ev AND account_id=host;
 result:=app.read_event_participant_handles(ev)->'data';
 IF result->>'allReady' IS DISTINCT FROM 'false'
 OR result->'occupiedSeats' IS DISTINCT FROM '[0,1,2,3]'::jsonb
 OR jsonb_array_length(result->'sponsoredBots') IS DISTINCT FROM 3
 OR (result->'sponsoredBots'->0) ? 'account_id'
 THEN RAISE EXCEPTION 'Blind lobby controls missing %',result; END IF;
 UPDATE app.event_participant SET is_ready=true WHERE event_id=ev AND account_id=host;
 IF app.read_event_participant_handles(ev)#>>'{data,allReady}' IS DISTINCT FROM 'true'
 THEN RAISE EXCEPTION 'Blind lobby unable to start'; END IF;
 -- This visibility fixture represents a draft with packs already dealt.
 INSERT INTO app.event_draft_pack(event_id,pack_number,origin_seat_index,holder_participant_id)
 SELECT ev,1,seat_index,id FROM app.event_participant WHERE event_id=ev;
 UPDATE app.event SET state='drafting' WHERE id=ev;
 UPDATE app.event_participant SET pod_index=seat_index%2 WHERE event_id=ev;
 result:=app.read_event_participant_handles(ev)->'data';
 IF result->'ownPodSeats' IS DISTINCT FROM '[0,2]'::jsonb
 OR result->'sponsoredBots' IS DISTINCT FROM 'null'::jsonb
 THEN RAISE EXCEPTION 'Blind pod exposed other seats %',result; END IF;
 UPDATE app.event SET state='lobby' WHERE id=ev;
 subject:=gen_random_uuid();
 INSERT INTO auth.users(id) VALUES(subject);
 PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
 INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
 VALUES(gen_random_uuid(),subject,'Guest'||left(md5(subject::text),12),'email_code',now(),'active');
 PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
 result:=app.read_event_participant_handles(ev)->'data';
 IF result->'sponsoredBots' IS DISTINCT FROM 'null'::jsonb OR result->'allReady' IS DISTINCT FROM 'null'::jsonb
 OR app.set_event_ai_bot_tier(ev,second_bot,'normal')->>'status' IS DISTINCT FROM 'fail'
 THEN RAISE EXCEPTION 'Guest got host controls %',result; END IF;
 PERFORM set_config('request.jwt.claims','{}',true);
 IF app.set_event_ai_bot_tier(ev,first_bot,'normal')->>'status' <> 'fail' THEN RAISE EXCEPTION 'Anonymous edit'; END IF;
END $test$;
ROLLBACK;
