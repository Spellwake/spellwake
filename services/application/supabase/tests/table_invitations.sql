-- Rollback only. Load the test_fixture helpers from tests/bootstrap.sql
-- in this transaction, as for table_bot_seats.sql.
BEGIN;
DO $test$
DECLARE
  host_subject uuid := gen_random_uuid();
  guest_subject uuid := gen_random_uuid();
  host uuid := gen_random_uuid();
  guest uuid := gen_random_uuid();
  profile uuid;
  fmt uuid;
  ev uuid;
  original_code text;
  new_code text;
  result jsonb;
BEGIN
  IF has_function_privilege('anon','app.read_event_invitation(uuid,text)','EXECUTE')
    OR has_function_privilege('anon','app.invite_event_friend(uuid,uuid)','EXECUTE')
    OR has_function_privilege('anon','app.list_friend_event_invitations(uuid)','EXECUTE')
    OR has_table_privilege('authenticated','app.event_friend_invite','SELECT')
    OR NOT has_function_privilege('authenticated','app.invite_event_friend(uuid,uuid)','EXECUTE')
    OR NOT has_function_privilege('authenticated','app.list_friend_event_invitations(uuid)','EXECUTE')
    THEN RAISE EXCEPTION 'Invitation privileges changed'; END IF;
  INSERT INTO auth.users(id) VALUES(host_subject),(guest_subject);
  PERFORM test_fixture.seed_auth_authority(host_subject,gen_random_uuid());
  PERFORM test_fixture.seed_auth_authority(guest_subject,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state) VALUES
    (host,host_subject,'Host'||left(md5(host::text),12),'email_code',now(),'active'),
    (guest,guest_subject,'Guest'||left(md5(guest::text),12),'email_code',now(),'active');
  SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='commander_ffa' AND seat_capacity=4 AND matchmaking_config IS NULL;
  INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
    VALUES('player',host,'open','Commander','constructed','single_match',profile,fmt,2,2,true,'open','lobby')
    RETURNING id INTO ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id)
    VALUES(ev,0,'human',host);

  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  IF app.read_event_invitation(ev,null)->>'state' IS DISTINCT FROM 'available'
    OR app.invite_event_friend(ev,host) THEN RAISE EXCEPTION 'Unexpected guest access'; END IF;
  UPDATE app.event SET visibility='friends_only' WHERE id=ev;
  IF app.read_event_invitation(ev,null) IS DISTINCT FROM '{"state":"friends_only"}'::jsonb THEN RAISE EXCEPTION 'Non-friend admitted'; END IF;
  UPDATE app.event SET visibility='invite_only' WHERE id=ev RETURNING invite_code INTO original_code;
  IF original_code IS NULL OR app.read_event_invitation(ev,null) IS DISTINCT FROM '{"state":"private"}'::jsonb
    OR app.read_event_invitation(ev,'incorrect') IS DISTINCT FROM '{"state":"private"}'::jsonb
    OR app.read_event_invitation(ev,original_code)->>'state' IS DISTINCT FROM 'available'
    OR app.join_event_lobby(ev)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Private access did not require proof'; END IF;
  UPDATE app.event SET visibility='open' WHERE id=ev;
  UPDATE app.event SET visibility='invite_only' WHERE id=ev RETURNING invite_code INTO new_code;
  IF new_code IS NULL OR app.read_event_invitation(ev,original_code) IS DISTINCT FROM '{"state":"private"}'::jsonb
    OR app.join_event_lobby(ev,p_invite_code=>original_code)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Old private link still valid'; END IF;
  UPDATE app.event SET lobby_expires_at=now()-interval '1 second' WHERE id=ev;
  IF app.read_event_invitation(ev,new_code) IS NOT NULL THEN RAISE EXCEPTION 'Expired link'; END IF;
  UPDATE app.event SET lobby_expires_at=now()+interval '1 hour' WHERE id=ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,sponsor_account_id,ai_tier)
    VALUES(ev,1,'ai',host,'normal');
  IF app.read_event_invitation(ev,new_code) IS DISTINCT FROM '{"state":"full"}'::jsonb
    THEN RAISE EXCEPTION 'Full lobby should have no metadata'; END IF;
  DELETE FROM app.event_participant WHERE event_id=ev AND seat_index=1;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(host_subject)::text,true);
  IF app.invite_event_friend(ev,guest) THEN RAISE EXCEPTION 'Invited non-friend'; END IF;
  INSERT INTO app.friendship(account_low_id,account_high_id,requested_by_id,state,accepted_at)
    VALUES(least(host,guest),greatest(host,guest),host,'accepted',now());
  IF NOT app.invite_event_friend(ev,guest) OR NOT app.invite_event_friend(ev,guest)
    THEN RAISE EXCEPTION 'Friend invite failed'; END IF;
  IF (SELECT count(*) FROM app.notification WHERE recipient_id=guest AND source_kind='event_invite'
    AND source_ref=ev::text AND position(new_code in body)=0)<>1 THEN RAISE EXCEPTION 'Unsafe or duplicate notification'; END IF;
  IF jsonb_array_length(app.list_friend_event_invitations(guest))<>1
    OR app.list_friend_event_invitations(guest)->0->>'state' IS DISTINCT FROM 'open'
    OR app.list_friend_event_invitations(guest)->0 ? 'inviteCode'
    THEN RAISE EXCEPTION 'Host DM table invite list incorrect'; END IF;

  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  IF jsonb_array_length(app.list_friend_event_invitations(host))<>1
    OR app.list_friend_event_invitations(host)->0->>'state' IS DISTINCT FROM 'open'
    THEN RAISE EXCEPTION 'Guest DM table invite list incorrect'; END IF;
  result:=app.read_event_invitation(ev,null);
  IF result->>'state' IS DISTINCT FROM 'available' OR result->>'inviteCode' IS NOT NULL
    OR result->'event' ?| array['invite_code','participants','messages']
    THEN RAISE EXCEPTION 'Incorrect named preview'; END IF;
  UPDATE app.event SET countdown_ends_at=now()+interval '5 seconds' WHERE id=ev;
  IF app.join_event_lobby(ev)->>'status' IS DISTINCT FROM 'fail'
    OR app.read_event_invitation(ev,null) IS NOT NULL THEN RAISE EXCEPTION 'Joined during countdown'; END IF;
  UPDATE app.event SET countdown_ends_at=NULL WHERE id=ev;
  result:=app.join_event_lobby(ev);
  IF result->>'status' IS DISTINCT FROM 'success' OR app.read_event_invitation(ev,null)->>'state' IS DISTINCT FROM 'seated'
    THEN RAISE EXCEPTION 'Named join failed %',result; END IF;
  IF app.list_friend_event_invitations(host)->0->>'state' IS DISTINCT FROM 'joined'
    THEN RAISE EXCEPTION 'Joined DM table invite state incorrect'; END IF;

  -- Seated non-host players may invite their friends to open player tables and
  -- system events, but never to private or friends-only player tables.
  DECLARE
    third_subject uuid := gen_random_uuid();
    third uuid := gen_random_uuid();
    sys_ev uuid;
  BEGIN
    INSERT INTO auth.users(id) VALUES(third_subject);
    PERFORM test_fixture.seed_auth_authority(third_subject,gen_random_uuid());
    INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state) VALUES
      (third,third_subject,'Third'||left(md5(third::text),12),'email_code',now(),'active');
    INSERT INTO app.friendship(account_low_id,account_high_id,requested_by_id,state,accepted_at)
      VALUES(least(guest,third),greatest(guest,third),guest,'accepted',now());
    UPDATE app.event SET target_seats=4 WHERE id=ev;

    -- Guest is seated in ev, which is still invite_only: guest must not be able to invite third.
    IF app.invite_event_friend(ev,third) THEN RAISE EXCEPTION 'Guest invited into private table'; END IF;
    UPDATE app.event SET visibility='friends_only' WHERE id=ev;
    IF app.invite_event_friend(ev,third) THEN RAISE EXCEPTION 'Guest invited into friends_only table'; END IF;

    -- Switch to open: now seated guest can invite third, and both see the DM invite card.
    UPDATE app.event SET visibility='open' WHERE id=ev;
    IF NOT app.invite_event_friend(ev,third) THEN RAISE EXCEPTION 'Seated guest could not invite to open table'; END IF;
    IF app.read_event_invitation(ev,null)->'invited' IS DISTINCT FROM jsonb_build_array(third)
      THEN RAISE EXCEPTION 'Seated guest invited list incorrect'; END IF;
    IF jsonb_array_length(app.list_friend_event_invitations(third))<>1
      OR app.list_friend_event_invitations(third)->0->>'senderId' IS DISTINCT FROM guest::text
      THEN RAISE EXCEPTION 'Seated guest DM invite card missing'; END IF;

    -- System scheduled event: seated participant can invite their friend.
    DELETE FROM app.event_participant WHERE event_id=ev AND account_id=guest;
    UPDATE app.event SET state='canceled' WHERE id=ev;
    INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
      table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
      VALUES('system_scheduled',NULL,'collection','Weekly Spotlight','constructed','swiss',profile,fmt,16,4,false,'open','lobby')
      RETURNING id INTO sys_ev;
    IF app.invite_event_friend(sys_ev,third) THEN RAISE EXCEPTION 'Unseated user invited to system event'; END IF;
    INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id)
      VALUES(sys_ev,0,'human',guest);
    IF NOT app.invite_event_friend(sys_ev,third) THEN RAISE EXCEPTION 'Seated participant could not invite to system event'; END IF;
    IF app.read_event_invitation(sys_ev,null)->'invited' IS DISTINCT FROM jsonb_build_array(third)
      THEN RAISE EXCEPTION 'System event invited list incorrect'; END IF;
    IF jsonb_array_length(app.list_friend_event_invitations(third))<>2
      THEN RAISE EXCEPTION 'System event DM invite card missing'; END IF;
  END;
END $test$;
ROLLBACK;
