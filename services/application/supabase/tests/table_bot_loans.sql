-- Same rollback-only authority setup as table_bot_seats.sql. Requires the
-- qualified Commander pool. Does not open a match or start any controllers.
BEGIN;
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  host uuid := gen_random_uuid();
  fmt uuid;
  profile uuid;
  ev uuid;
  bot uuid;
  deck_key uuid;
  revision uuid;
  response jsonb;
  source app.deck;
  room_key uuid;
BEGIN
  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='commander_ffa' AND seat_capacity=4;
  SELECT d.* INTO STRICT source FROM app.deck d JOIN app.ai_system_pool_entry p ON p.deck_id=d.id
    WHERE p.active AND p.stage2_verified AND d.format_id=fmt AND d.mode='open' ORDER BY d.id LIMIT 1;
  INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
    VALUES(host,'account','open',fmt,source.name,source.back_id,source.sleeve_id,source.dice_id)
    RETURNING id INTO deck_key;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(deck_key,1,now())
    RETURNING id INTO revision;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision,definition_id,printing_id,section,quantity FROM app.deck_entry
    WHERE revision_id=source.current_revision_id;
  UPDATE app.deck_revision SET sealed_at=now() WHERE id=revision;
  UPDATE app.deck SET current_revision_id=revision WHERE id=deck_key;
  INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
    VALUES('player',host,'open','Private pod','constructed','single_match',profile,fmt,4,4,true,'invite_only','lobby')
    RETURNING id INTO ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,deck_revision_id,is_ready)
    VALUES(ev,0,'human',host,revision,true);
  bot:=(app.add_event_ai_bot_seat(ev,'normal',null,null,3)#>>'{data,participantId}')::uuid;
  PERFORM app.add_event_ai_bot_seat(ev,'normal',null,null,1);
  PERFORM app.add_event_ai_bot_seat(ev,'normal',null,null,2);
  response:=app.set_event_lent_decks(ev,bot,ARRAY[deck_key]);
  IF response#>>'{data,lentCount}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'Loan failed %',response; END IF;
  response:=app.set_event_ai_bot_tier(ev,bot,'advanced');
  IF response->>'status' IS DISTINCT FROM 'success'
    OR NOT EXISTS (SELECT FROM app.event_lent_deck l JOIN app.event_participant p ON p.id=l.participant_id
      WHERE l.event_id=ev AND l.participant_id=bot AND l.deck_revision_id=revision
        AND p.seat_index=3 AND p.ai_tier='advanced')
    THEN RAISE EXCEPTION 'Tier change lost loan or seat %',response; END IF;
  UPDATE app.event SET countdown_ends_at=now()+interval '5 seconds' WHERE id=ev;
  IF app.select_event_deck(ev,revision)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Deck changed during countdown'; END IF;
  UPDATE app.event SET state='running',countdown_ends_at=null WHERE id=ev;
  -- The next seat needs a pool deck. Force that lookup to fail after the
  -- loan has been bound, then retry against the actual legality revision.
  response:=app.provision_event_backing_room(ev,profile,gen_random_uuid());
  IF response#>>'{data,botDeck}' IS DISTINCT FROM 'unavailable'
    THEN RAISE EXCEPTION 'Expected an interrupted launch %',response; END IF;
  SELECT id INTO STRICT room_key FROM app.room WHERE launch_event_id=ev;
  IF NOT EXISTS(SELECT FROM app.room_slot WHERE room_id=room_key AND seat_index=3 AND deck_revision_id=revision)
    THEN RAISE EXCEPTION 'First binding missed loan'; END IF;
  response:=app.provision_event_backing_room(ev,profile);
  IF response#>>'{data,phase}' IS DISTINCT FROM 'preparing'
    OR NOT EXISTS(SELECT FROM app.room_slot WHERE room_id=room_key AND seat_index=3
      AND ai_tier='advanced' AND deck_revision_id=revision)
    OR NOT EXISTS(SELECT FROM app.event_lent_deck WHERE event_id=ev AND participant_id=bot AND deck_revision_id=revision)
    THEN RAISE EXCEPTION 'Retry lost loan %',response; END IF;
END $test$;
ROLLBACK;
