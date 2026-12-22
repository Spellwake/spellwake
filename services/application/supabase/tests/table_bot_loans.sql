-- Same rollback-only authority setup as table_bot_seats.sql. Requires the
-- qualified Commander pool. Does not open a match or start any controllers.
BEGIN;
SELECT app.report_event_worker();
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
  resolved uuid;
  offers uuid[];
  extra uuid;
  extra_rev uuid;
BEGIN
  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='commander_ffa' AND seat_capacity=4 AND matchmaking_config IS NULL;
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
  -- Missing pool coverage must fail at Add bot, before any seat or hold is written.
  PERFORM set_config('request.headers',jsonb_build_object('x-commander-legality',gen_random_uuid())::text,true);
  response:=app.add_event_ai_bot_seat(ev,'normal',null,null,3);
  IF response#>>'{data,botDeck}' IS NULL OR EXISTS (
    SELECT FROM app.event_participant WHERE event_id=ev AND controller_kind='ai'
  ) THEN RAISE EXCEPTION 'Added a bot without a legal preset %',response; END IF;
  PERFORM set_config('request.headers','{}',true);
  bot:=(app.add_event_ai_bot_seat(ev,'normal',null,null,3)#>>'{data,participantId}')::uuid;
  PERFORM app.add_event_ai_bot_seat(ev,'normal',null,null,1);
  PERFORM app.add_event_ai_bot_seat(ev,'normal',null,null,2);
  IF (SELECT count(*) FROM app.event_participant WHERE event_id=ev AND controller_kind='ai' AND is_ready) <> 3
    OR EXISTS (SELECT FROM app.event_lent_deck WHERE event_id=ev)
    THEN RAISE EXCEPTION 'New bots should be ready without loans'; END IF;
  IF NOT EXISTS (SELECT FROM app.event WHERE id=ev AND countdown_ends_at IS NOT NULL)
    THEN RAISE EXCEPTION 'Last bot did not start countdown'; END IF;
  PERFORM app.trigger_event_countdown(ev,true);
  -- Name-only imports acquire deterministic art without mutating the old seal.
  response:=app.save_deck_contents(host,deck_key,revision,(
    SELECT jsonb_agg(jsonb_build_object('definitionId',card,'section',zone,'quantity',qty::text))
    FROM (SELECT definition_id AS card,section AS zone,sum(quantity) AS qty
      FROM app.deck_entry WHERE revision_id=revision GROUP BY definition_id,section) cards
  ),gen_random_uuid());
  SELECT current_revision_id INTO resolved FROM app.deck WHERE id=deck_key;
  IF resolved IS NOT DISTINCT FROM revision OR EXISTS (
    SELECT FROM app.deck_entry WHERE revision_id=resolved AND printing_id IS NULL
  ) THEN RAISE EXCEPTION 'Missing default printing %',response; END IF;
  UPDATE app.event_participant SET is_ready=true WHERE event_id=ev AND account_id=host;
  PERFORM app.select_event_deck(ev,resolved);
  IF EXISTS (SELECT FROM app.event_participant WHERE event_id=ev AND account_id=host AND is_ready)
    THEN RAISE EXCEPTION 'Readiness survived revision change'; END IF;
  PERFORM set_config('request.headers',jsonb_build_object('x-commander-legality',gen_random_uuid())::text,true);
  response:=app.set_event_ready(ev,true);
  IF response#>>'{data,isReady}' IS DISTINCT FROM 'true' OR EXISTS (
    SELECT FROM app.event WHERE id=ev AND countdown_ends_at IS NOT NULL
  ) OR EXISTS (SELECT FROM app.event_participant WHERE id=bot AND is_ready)
    THEN RAISE EXCEPTION 'Missing bot deck allowed countdown %',response; END IF;
  PERFORM set_config('request.headers','{}',true);
  response:=app.set_event_ready(ev,true);
  IF response->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS (
    SELECT FROM app.event WHERE id=ev AND countdown_ends_at IS NOT NULL
  ) THEN RAISE EXCEPTION 'Ready did not start countdown %',response; END IF;
  IF app.set_event_lent_decks(ev,bot,ARRAY[deck_key])->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Loan changed during countdown'; END IF;
  PERFORM app.trigger_event_countdown(ev,true);
  PERFORM app.select_event_deck(ev,revision);
  revision:=resolved;
  offers := ARRAY[deck_key];
  FOR i IN 2..5 LOOP
    INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
      VALUES(host,'account','open',fmt,'Offer '||i,source.back_id,source.sleeve_id,source.dice_id)
      RETURNING id INTO extra;
    INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(extra,1,now()) RETURNING id INTO extra_rev;
    INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
      SELECT extra_rev,definition_id,printing_id,section,quantity FROM app.deck_entry WHERE revision_id=revision;
    UPDATE app.deck_revision SET sealed_at=now() WHERE id=extra_rev;
    UPDATE app.deck SET current_revision_id=extra_rev WHERE id=extra;
    offers := array_append(offers,extra);
  END LOOP;
  response:=app.set_event_lent_decks(ev,bot,offers);
  IF response#>>'{data,lentCount}' IS DISTINCT FROM '5' OR
    (SELECT count(*) FROM app.event_lent_deck WHERE event_id=ev AND participant_id=bot) <> 5
    THEN RAISE EXCEPTION 'Five-deck offer failed %',response; END IF;
  response:=app.set_event_lent_decks(ev,bot,ARRAY[]::uuid[]);
  IF response#>>'{data,lentCount}' IS DISTINCT FROM '0'
    OR NOT EXISTS (SELECT FROM app.event_participant WHERE id=bot AND is_ready)
    THEN RAISE EXCEPTION 'Clearing loans must leave a ready bot %',response; END IF;
  response:=app.set_event_lent_decks(ev,bot,ARRAY[deck_key]);
  IF response#>>'{data,lentCount}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'Loan failed %',response; END IF;
  response:=app.set_event_ai_bot_tier(ev,bot,'advanced');
  IF response->>'status' IS DISTINCT FROM 'success'
    OR NOT EXISTS (SELECT FROM app.event_lent_deck l JOIN app.event_participant p ON p.id=l.participant_id
      WHERE l.event_id=ev AND l.participant_id=bot AND l.deck_revision_id=revision
        AND p.seat_index=3 AND p.ai_tier='advanced')
    THEN RAISE EXCEPTION 'Tier change lost loan or seat %',response; END IF;
  PERFORM app.set_event_ready(ev,true);
  IF app.select_event_deck(ev,revision)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Deck changed during countdown'; END IF;
  UPDATE app.event SET state='running',countdown_ends_at=now()-interval '1 second' WHERE id=ev;
  -- The next seat needs a pool deck. Force that lookup to fail after the
  -- loan has been bound, then retry against the actual legality revision.
  response:=app.provision_event_backing_room(ev,profile,gen_random_uuid());
  IF response#>>'{data,botDeck}' IS DISTINCT FROM 'unavailable'
    THEN RAISE EXCEPTION 'Expected an interrupted launch %',response; END IF;
  SELECT id INTO STRICT room_key FROM app.room WHERE launch_event_id=ev;
  IF NOT EXISTS(SELECT FROM app.room_slot WHERE room_id=room_key AND seat_index=3 AND deck_revision_id=revision)
    THEN RAISE EXCEPTION 'First binding missed loan'; END IF;
  response:=app.select_event_deck(ev,resolved);
  IF response->>'status' IS DISTINCT FROM 'success'
    OR NOT EXISTS(SELECT FROM app.room_slot WHERE room_id=room_key AND account_id=host AND deck_revision_id=resolved)
    THEN RAISE EXCEPTION 'Host could not repair pre-reservation deck %',response; END IF;
  response:=app.provision_event_backing_room(ev,profile);
  IF response#>>'{data,phase}' IS DISTINCT FROM 'preparing'
    OR NOT EXISTS(SELECT FROM app.room_slot WHERE room_id=room_key AND seat_index=3
      AND ai_tier='advanced' AND deck_revision_id=revision)
    OR NOT EXISTS(SELECT FROM app.event_lent_deck WHERE event_id=ev AND participant_id=bot AND deck_revision_id=revision)
    THEN RAISE EXCEPTION 'Retry lost loan %',response; END IF;
END $test$;
ROLLBACK;
