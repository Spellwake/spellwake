-- Integration check against a populated Commander catalogue. Pass a live
-- release_id and legality_id via psql -v to reproduce a specific pinned game.
BEGIN;
SELECT app.report_event_worker();
\if :{?release_id}
SELECT set_config('request.headers',jsonb_build_object(
  'x-commander-release', :'release_id', 'x-commander-legality', :'legality_id')::text,true);
\endif
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  host uuid := gen_random_uuid();
  profile uuid;
  fmt uuid;
  ev uuid;
  response jsonb;
  source app.deck;
  deck_key uuid;
  revision uuid;
  headers jsonb := coalesce(nullif(current_setting('request.headers',true),''),'{}')::jsonb;
  release_pin uuid := (headers->>'x-commander-release')::uuid;
  legality_pin uuid := (headers->>'x-commander-legality')::uuid;
  assignments uuid[];
  guest uuid := gen_random_uuid();
  guest_subject uuid := gen_random_uuid();
  guest_seat uuid;
  deadline timestamptz;
  loan_room uuid;
BEGIN
  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='commander_ffa' AND seat_capacity=4 AND matchmaking_config IS NULL;
  response:=app.select_ai_pool_deck(jsonb_build_object('formatId',fmt,'legalityRevisionId',legality_pin,'releaseId',release_pin));
  IF response->>'found' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'No preset for the game %',response; END IF;
  SELECT * INTO STRICT source FROM app.deck WHERE id=(response->>'deckId')::uuid;
  INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
    VALUES(host,'account','open',fmt,source.name,source.back_id,source.sleeve_id,source.dice_id)
    RETURNING id INTO deck_key;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(deck_key,1,now()) RETURNING id INTO revision;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision,definition_id,printing_id,section,quantity FROM app.deck_entry WHERE revision_id=source.current_revision_id;
  UPDATE app.deck_revision SET sealed_at=now() WHERE id=revision;
  UPDATE app.deck SET current_revision_id=revision WHERE id=deck_key;
  INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
    VALUES('player',host,'open','Private pod','constructed','single_match',profile,fmt,4,4,true,'invite_only','lobby')
    RETURNING id INTO ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,deck_revision_id)
    VALUES(ev,0,'human',host,revision);
  -- A guest without a deck cannot block the host's personal Ready.
  INSERT INTO auth.users(id) VALUES(guest_subject);
  PERFORM test_fixture.seed_auth_authority(guest_subject,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(guest,guest_subject,'Guest'||left(md5(guest_subject::text),12),'email_code',now(),'active');
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id)
    VALUES(ev,3,'human',guest) RETURNING id INTO guest_seat;
  FOR i IN 1..2 LOOP
    response:=app.add_event_ai_bot_seat(ev,'normal',null,null,i);
    IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Add bot failed %',response; END IF;
  END LOOP;
  response:=app.set_event_ready(ev,true);
  IF response#>>'{data,isReady}' IS DISTINCT FROM 'true' OR response#>>'{data,countdownEndsAt}' IS NOT NULL
    OR app.trigger_event_countdown(ev,false)->>'status' IS DISTINCT FROM 'fail'
    OR app.start_event(ev)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Waiting on guest %',response; END IF;
  response:=app.set_event_ready(ev,false);
  IF response#>>'{data,isReady}' IS DISTINCT FROM 'false'
    OR response#>>'{data,countdownEndsAt}' IS NOT NULL
    OR EXISTS (SELECT FROM app.event_participant WHERE event_id=ev AND account_id=host AND is_ready)
    OR app.start_event(ev)#>>'{data,countdownCancelled}' IS NULL
    THEN RAISE EXCEPTION 'Cannot unready before countdown %',response; END IF;
  IF app.set_event_ready(ev,true)#>>'{data,isReady}' IS DISTINCT FROM 'true'
    THEN RAISE EXCEPTION 'Cannot ready again while waiting for guest'; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  IF app.select_event_deck(ev,revision)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Guest used a private deck'; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  PERFORM app.set_event_lent_decks(ev,guest_seat,ARRAY[deck_key]);
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  IF app.set_event_ready(ev,true)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Guest readied without choosing a deck'; END IF;
  PERFORM app.select_event_deck(ev,revision);
  response:=app.set_event_ready(ev,true);
  deadline:=(response#>>'{data,countdownEndsAt}')::timestamptz;
  IF deadline IS NULL OR deadline-clock_timestamp() NOT BETWEEN interval '4 seconds' AND interval '5 seconds'
    THEN RAISE EXCEPTION 'Expected five-second countdown %',response; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  response:=app.start_event(ev);
  IF response->>'status' IS DISTINCT FROM 'fail'
    OR (response#>>'{data,countdownEndsAt}')::timestamptz IS DISTINCT FROM deadline
    OR coalesce((response#>>'{data,remainingMs}')::int,0) NOT BETWEEN 1 AND 5000
    OR (app.trigger_event_countdown(ev,false)#>>'{data,countdownEndsAt}')::timestamptz IS DISTINCT FROM deadline
    THEN RAISE EXCEPTION 'Host bypassed or reset the timer'; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  response:=app.trigger_event_countdown(ev,true);
  IF response->'data' IS DISTINCT FROM jsonb_build_object('eventId',ev,'countdownEndsAt',null)
    OR EXISTS (SELECT FROM app.event WHERE id=ev AND countdown_ends_at IS NOT NULL)
    OR EXISTS (SELECT FROM app.event_participant WHERE event_id=ev AND is_ready IS DISTINCT FROM (id<>guest_seat))
    THEN RAISE EXCEPTION 'Guest Stop affected other seats %',response; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  IF app.start_event(ev)#>>'{data,countdownCancelled}' IS NULL THEN RAISE EXCEPTION 'Started after guest Stop'; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  response:=app.set_event_ready(ev,true);
  IF (response#>>'{data,countdownEndsAt}')::timestamptz IS NULL
    OR (response#>>'{data,countdownEndsAt}')::timestamptz <= deadline
    THEN RAISE EXCEPTION 'No fresh clock on Ready %',response; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  response:=app.trigger_event_countdown(ev,true);
  IF response->'data' IS DISTINCT FROM jsonb_build_object('eventId',ev,'countdownEndsAt',null)
    OR EXISTS (SELECT FROM app.event_participant WHERE event_id=ev AND is_ready IS DISTINCT FROM (account_id IS DISTINCT FROM host))
    THEN RAISE EXCEPTION 'Host Stop affected other seats %',response; END IF;
  IF app.start_event(ev)#>>'{data,countdownCancelled}' IS NULL THEN RAISE EXCEPTION 'Started after host Stop'; END IF;
  -- Branch this fixture to check the human loan through room creation,
  -- then roll it back to exercise a bot-only opponent lineup.
  BEGIN
    PERFORM app.set_event_ready(ev,true);
    UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=ev;
    PERFORM app.start_event(ev);
    response:=app.provision_event_backing_room(ev,profile,legality_pin,release_pin);
    SELECT id INTO STRICT loan_room FROM app.room WHERE launch_event_id=ev AND NOT share_host_decks;
    IF response#>>'{data,phase}' IS DISTINCT FROM 'preparing'
      OR NOT app.room_seat_can_use_deck(loan_room,guest,revision,'human')
      OR app.room_seat_can_use_deck(loan_room,gen_random_uuid(),revision,'human')
      THEN RAISE EXCEPTION 'Scoped loan authorization failed %',response; END IF;
    RAISE SQLSTATE 'ZX001';
  EXCEPTION WHEN SQLSTATE 'ZX001' THEN NULL;
  END;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(guest_subject)::text,true);
  PERFORM app.leave_event_lobby(ev);
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  response:=app.add_event_ai_bot_seat(ev,'normal',null,null,3);
  IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Replace guest failed %',response; END IF;
  response:=app.set_event_ready(ev,true);
  IF response->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS (
    SELECT FROM app.event WHERE id=ev AND countdown_ends_at IS NOT NULL
  ) THEN RAISE EXCEPTION 'Countdown failed %',response; END IF;
  UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=ev;
  response:=app.start_event(ev);
  IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Start failed %',response; END IF;
  FOR i IN 1..2 LOOP
    response:=app.provision_event_backing_room(ev,profile,legality_pin,release_pin);
    IF response#>>'{data,phase}' IS DISTINCT FROM 'preparing' OR EXISTS (
      SELECT FROM app.event_lent_deck WHERE event_id=ev
    ) THEN RAISE EXCEPTION 'Unexpected bot launch %',response; END IF;
    IF i=1 THEN
      SELECT array_agg(s.deck_revision_id ORDER BY s.seat_index) INTO assignments
      FROM app.room_slot s JOIN app.room r ON r.id=s.room_id
      JOIN app.deck d ON d.current_revision_id=s.deck_revision_id AND d.source_kind='system_pool'
      JOIN app.ai_system_pool_entry p ON p.deck_id=d.id AND p.active AND p.stage2_verified
      WHERE r.launch_event_id=ev AND s.controller_kind='ai';
      IF cardinality(assignments) IS DISTINCT FROM 3 THEN RAISE EXCEPTION 'Missing preset %',assignments; END IF;
    ELSIF assignments IS DISTINCT FROM (
      SELECT array_agg(s.deck_revision_id ORDER BY s.seat_index)
      FROM app.room_slot s JOIN app.room r ON r.id=s.room_id
      WHERE r.launch_event_id=ev AND s.controller_kind='ai'
    ) THEN RAISE EXCEPTION 'Bot deck changed on retry'; END IF;
  END LOOP;
  RAISE NOTICE 'Automatic bot decks, zero loans, stable on retry: %', assignments;
END $test$;
ROLLBACK;
