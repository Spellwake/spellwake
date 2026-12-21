-- Populated Standard catalogue integration. Pass -v release_id=... -v legality_id=... -v profile_id=...
-- to target a specific game release. Uses the auth fixture from ../tests/bootstrap.sql.
-- Every user, deck, binding and match rolls back.
BEGIN;
SELECT app.report_event_worker();
\if :{?release_id}
SELECT set_config('test.release_id', :'release_id', true),
       set_config('test.legality_id', :'legality_id', true);
\endif
\if :{?profile_id}
SELECT set_config('test.profile_id', :'profile_id', true);
\endif
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  host uuid := gen_random_uuid();
  pin uuid := current_setting('test.release_id', true)::uuid;
  legality uuid := current_setting('test.legality_id', true)::uuid;
  profile uuid := current_setting('test.profile_id', true)::uuid;
  generic_profile uuid;
  fmt uuid;
  ev uuid;
  response jsonb;
  source app.deck;
  deck_key uuid;
  revision uuid;
  lobby app.room;
  bot app.room_slot;
  binding app.ai_runner_binding;
  grant_id uuid;
  terms jsonb;
  inputs jsonb;
  proof text := 'native-constructed-ffa-candidate-v1/standard/test';
  latest uuid;
  rejected_match uuid;
  human_seat uuid;
  bot_seat uuid;
  unowned uuid;
  accepted jsonb;
  request_id uuid := gen_random_uuid();
  previous_room uuid;
  opening app.native_opening_selection;
  waiting_game uuid;
BEGIN
  IF has_function_privilege('authenticated','app.provision_event_backing_room(uuid,uuid,uuid,uuid)','EXECUTE')
     OR has_function_privilege('service_role','app.finish_free_player_match(uuid)','EXECUTE')
     OR has_function_privilege('anon','app.is_player_collection_room(uuid)','EXECUTE')
    THEN RAISE EXCEPTION 'Internal room privileges leaked'; END IF;
  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');
  SELECT id INTO STRICT fmt FROM app.format WHERE key='standard';
  SELECT id INTO STRICT generic_profile FROM app.table_profile_revision
    WHERE key='duel_1v1' AND revision_ref='v1';
  IF profile IS NULL THEN
    SELECT id INTO STRICT profile FROM app.table_profile_revision
      WHERE key='duel_1v1' AND revision_ref LIKE 'standard-collection-bo1-ai-%'
        AND admission_qualification_ref IS NOT NULL ORDER BY id LIMIT 1;
  END IF;
  IF pin IS NULL THEN
    SELECT q.id INTO STRICT pin FROM app.qualified_release q
      JOIN app.table_profile_revision t ON t.id=profile AND t.rules_ref=q.rules_ref
      WHERE q.release_ref LIKE 'local-ranked-%' ORDER BY q.id LIMIT 1;
    SELECT legality_revision_id INTO STRICT legality FROM app.ai_system_pool_entry
      WHERE active AND stage2_verified AND format_key='standard' ORDER BY deck_id LIMIT 1;
  END IF;
  -- A new legality revision (including a copy made for an unrelated format)
  -- does not invalidate every existing preset. Recheck its cards individually.
  SELECT lr.id INTO STRICT latest FROM app.legality_revision lr
    WHERE lr.effective_at <= statement_timestamp()
      AND EXISTS (SELECT FROM app.card_legality c WHERE c.format_id=fmt AND c.legality_revision_id=lr.id)
    ORDER BY lr.effective_at DESC,lr.id DESC LIMIT 1;
  response := app.select_ai_pool_deck(jsonb_build_object('formatId',fmt,'playMode','collection'));
  IF response->>'found' IS DISTINCT FROM 'true' OR EXISTS (
    SELECT FROM app.deck_entry de
    LEFT JOIN app.card_legality c ON c.format_id=fmt AND c.legality_revision_id=latest
      AND c.definition_id=de.definition_id
    JOIN app.card_definition cd ON cd.id=de.definition_id
    WHERE de.revision_id=(response->>'deckRevisionId')::uuid AND de.section<>'considering'
      AND (c.status IS DISTINCT FROM 'legal' OR cd.stage2_playable IS NOT TRUE)
  ) THEN RAISE EXCEPTION 'Invalid automatic current Standard selection %',response; END IF;
  response := app.select_ai_pool_deck(jsonb_build_object(
    'formatId',fmt,'legalityRevisionId',legality,'releaseId',pin,'playMode','collection'));
  IF response->>'found' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'No Standard preset %',response; END IF;
  SELECT * INTO STRICT source FROM app.deck WHERE id=(response->>'deckId')::uuid;
  INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
    VALUES(host,'account','collection',fmt,'Inventory basics',source.back_id,source.sleeve_id,source.dice_id)
    RETURNING id INTO deck_key;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(deck_key,1,now()) RETURNING id INTO revision;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision,body.definition_id,printing.id,'main',60
    FROM app.release_card_program program
    JOIN app.card_definition_revision body ON body.id=program.definition_revision_id
    JOIN app.printing printing ON printing.definition_id=body.definition_id
    JOIN app.card_legality rule ON rule.definition_id=body.definition_id AND rule.format_id=fmt
       AND rule.legality_revision_id=legality AND rule.status='legal'
    WHERE program.release_id=pin AND program.unlimited_basic_land LIMIT 1;
  IF NOT FOUND THEN RAISE EXCEPTION 'No unlimited Standard basic land'; END IF;
  UPDATE app.deck_revision SET sealed_at=now() WHERE id=revision;
  UPDATE app.deck SET current_revision_id=revision WHERE id=deck_key;
  INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
    VALUES('player',host,'collection','Private duel','constructed','single_match',generic_profile,fmt,2,2,true,'invite_only','lobby')
    RETURNING id INTO ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,deck_revision_id,is_ready)
    VALUES(ev,0,'human',host,revision,false);
  PERFORM set_config('request.headers',jsonb_build_object(
    'x-constructed-release',pin,'x-constructed-legality',legality)::text,true);
  response := app.add_event_ai_bot_seat(ev,'normal',NULL,NULL,1);
  IF response->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS (
    SELECT FROM app.event_participant WHERE event_id=ev AND controller_kind='ai'
      AND is_ready AND sponsor_account_id=host AND deck_revision_id IS NULL
  ) THEN RAISE EXCEPTION 'Automatic Collection bot readiness failed %',response; END IF;
  UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=ev;
  IF app.provision_event_backing_room(ev,profile,legality,pin)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Provisioned with unready human'; END IF;
  UPDATE app.event_participant SET is_ready=true WHERE event_id=ev AND account_id=host;
  UPDATE app.event SET countdown_ends_at=clock_timestamp()+interval '1 minute' WHERE id=ev;
  IF app.provision_event_backing_room(ev,profile,legality,pin)->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Provisioned early'; END IF;
  UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=ev;
  response := app.start_event(ev);
  IF response#>>'{data,state}' IS DISTINCT FROM 'preparing'
    OR response#>>'{data,playMode}' IS DISTINCT FROM 'collection'
    OR response#>>'{data,hasAi}' IS DISTINCT FROM 'true'
    OR NOT EXISTS (SELECT FROM app.event WHERE id=ev AND state='lobby' AND started_at IS NULL)
    THEN RAISE EXCEPTION 'Host intent started or lost the lobby %',response; END IF;
  IF app.provision_event_backing_room(ev,generic_profile,legality,pin)->>'status' IS DISTINCT FROM 'fail'
    OR EXISTS (SELECT FROM app.room WHERE launch_event_id=ev)
    THEN RAISE EXCEPTION 'Accepted unqualified profile'; END IF;
  IF app.provision_event_backing_room(ev,profile,gen_random_uuid(),pin)#>>'{data,botDeck}' IS DISTINCT FROM 'unavailable'
    OR app.provision_event_backing_room(ev,profile,legality,gen_random_uuid())#>>'{data,botDeck}' IS DISTINCT FROM 'unavailable'
    THEN RAISE EXCEPTION 'Ignored service pins'; END IF;
  FOR attempt IN 1..2 LOOP
    response := app.provision_event_backing_room(ev,profile,legality,pin);
    IF response#>>'{data,phase}' IS DISTINCT FROM 'preparing' THEN RAISE EXCEPTION 'Bootstrap failed %',response; END IF;
    SELECT * INTO STRICT lobby FROM app.room WHERE launch_event_id=ev;
    IF previous_room=lobby.id THEN RAISE EXCEPTION 'Reused a stopped room'; END IF;
    SELECT * INTO STRICT bot FROM app.room_slot WHERE room_id=lobby.id AND controller_kind='ai';
    IF lobby.profile_id <> profile OR NOT app.is_player_collection_room(lobby.id)
      OR app.room_seat_can_use_deck(lobby.id,host,revision,'ai')
      OR app.room_seat_can_use_deck(lobby.id,host,bot.deck_revision_id,'human')
      OR app.room_seat_can_use_deck(lobby.id,gen_random_uuid(),revision,'human')
      OR app.room_seat_can_use_deck(lobby.id,gen_random_uuid(),bot.deck_revision_id,'ai')
      OR NOT app.room_seat_can_use_deck(lobby.id,host,bot.deck_revision_id,'ai')
      THEN RAISE EXCEPTION 'Collection deck isolation failed'; END IF;
    SELECT * INTO STRICT binding FROM app.ai_runner_binding WHERE room_slot_id=bot.id;
    response := app.observe_ai_provider(binding.id,1,binding.provider_start_receipt_id,'running',
      gen_random_uuid()::text,'provider-proof',gen_random_uuid());
    IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Provider failed %',response; END IF;
    response := app.issue_ai_grant(binding.id,1,gen_random_uuid()::text,gen_random_uuid());
    grant_id := (response#>>'{data,resourceId}')::uuid;
    IF grant_id IS NULL THEN RAISE EXCEPTION 'Grant failed %',response; END IF;
    response := app.observe_ai_grant_delivery(grant_id,0,'delivered','delivery-proof',gen_random_uuid());
    IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Delivery failed %',response; END IF;
    response := app.commit_ai_ready_confirmation(grant_id,1,bot.deck_revision_id,'qualified','authenticated',
      lobby.configuration_id,gen_random_uuid());
    IF response->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'AI ready failed %',response; END IF;
    response := app.provision_event_backing_room(ev,profile,legality,pin);
    IF response#>>'{data,phase}' IS DISTINCT FROM 'ready' THEN RAISE EXCEPTION 'AI preparation failed %',response; END IF;
    SELECT * INTO STRICT lobby FROM app.room WHERE launch_event_id=ev;
    response := app.read_native_room_source(lobby.id,lobby.revision,pin,legality);
    terms := response#>'{data,terms}';
    IF terms#>>'{slots,0,sourceStatus}' IS DISTINCT FROM 'available'
      OR terms#>>'{slots,1,sourceStatus}' IS DISTINCT FROM 'available'
      OR terms#>>'{slots,1,selectedRevisionId}' IS DISTINCT FROM bot.deck_revision_id::text
      THEN RAISE EXCEPTION 'Native source missing a deck'; END IF;
    IF app.native_constructed_room_policy(terms,jsonb_build_object('qualificationRef',proof,
        'releaseId',pin,'legalityRevisionId',legality),'countdown') IS NULL
      THEN RAISE EXCEPTION 'Native admission policy blocked the duel'; END IF;
    -- An otherwise legal human deck still requires the account to own the cards.
    -- Exercise admission directly, rolling this failed probe back before starting.
    BEGIN
      INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(deck_key,2,now()) RETURNING id INTO unowned;
      INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
        SELECT unowned,definition_id,printing_id,section,quantity FROM app.deck_entry WHERE revision_id=bot.deck_revision_id;
      UPDATE app.deck_revision SET sealed_at=now() WHERE id=unowned;
      INSERT INTO app.match(room_id,event_id,format_id,profile_id,legality_revision_id,mode,competitive,structure,
        state,revision,allow_custom_cards,share_host_decks,host_id)
        VALUES(lobby.id,ev,fmt,profile,legality,'collection',false,'bo1','admitting',0,false,false,host)
        RETURNING id INTO rejected_match;
      INSERT INTO app.match_seat(match_id,account_id,seat_index,controller_kind)
        VALUES(rejected_match,host,0,'human') RETURNING id INTO human_seat;
      INSERT INTO app.match_seat(match_id,sponsor_id,seat_index,controller_kind,ai_tier)
        VALUES(rejected_match,host,1,'ai','normal') RETURNING id INTO bot_seat;
      inputs := jsonb_build_array(
        jsonb_build_object('seatId',human_seat,'revisionId',unowned,'snapshotRef','test/human'),
        jsonb_build_object('seatId',bot_seat,'revisionId',bot.deck_revision_id,'snapshotRef','test/ai'));
      response := app.accept_match_decks(rejected_match,0,pin,proof,inputs,gen_random_uuid());
      IF response#>>'{data,collection}' IS DISTINCT FROM 'not enough available copies'
        THEN RAISE EXCEPTION 'Human ownership check failed %',response; END IF;
      inputs := jsonb_set(jsonb_set(inputs,'{0,revisionId}',to_jsonb(revision)),'{1,revisionId}',to_jsonb(revision));
      response := app.accept_match_decks(rejected_match,0,pin,proof,inputs,gen_random_uuid());
      IF response#>>'{data,deck}' IS DISTINCT FROM 'unavailable or incompatible'
        THEN RAISE EXCEPTION 'Bot borrowed host inventory %',response; END IF;
      RAISE EXCEPTION USING ERRCODE='SW999', MESSAGE='discard negative test match';
    EXCEPTION WHEN SQLSTATE 'SW999' THEN NULL;
    END;
    SELECT jsonb_agg(jsonb_build_object('slotId',s.id,'revisionId',s.deck_revision_id,
      'snapshotRef','test/'||s.id) ORDER BY s.seat_index) INTO inputs FROM app.room_slot s WHERE s.room_id=lobby.id;
    IF attempt=1 THEN
      -- A non-matching candidate must not consume the start. Stop retires the
      -- room, including a runner which already reported ready, before retry.
      response := app.start_room_match(lobby.id,lobby.revision,pin,legality,proof,
        jsonb_set(inputs,'{1,revisionId}',to_jsonb(revision)),gen_random_uuid());
      IF response#>>'{data,deck}' IS DISTINCT FROM 'selected revision changed'
        OR EXISTS (SELECT FROM app.match WHERE event_id=ev)
        OR NOT EXISTS (SELECT FROM app.event WHERE id=ev AND state='lobby' AND started_at IS NULL)
        THEN RAISE EXCEPTION 'Rejected reservation consumed the start %',response; END IF;
      response := app.provision_event_backing_room(ev,profile,legality,pin);
      IF response#>>'{data,phase}' IS DISTINCT FROM 'ready'
        OR response#>>'{data,roomId}' IS DISTINCT FROM lobby.id::text
        OR NOT app.ai_slot_ready(bot.id)
        THEN RAISE EXCEPTION 'Rejected candidate stranded a ready bot %',response; END IF;
      SELECT * INTO STRICT lobby FROM app.room WHERE launch_event_id=ev;
      response := app.trigger_event_countdown(ev,true);
      IF response->>'status' IS DISTINCT FROM 'success'
        OR NOT EXISTS (SELECT FROM app.event WHERE id=ev AND state='lobby' AND countdown_ends_at IS NULL)
        OR NOT EXISTS (SELECT FROM app.event_participant WHERE account_id=host AND event_id=ev AND NOT is_ready)
        OR NOT EXISTS (SELECT FROM app.room WHERE id=lobby.id AND state='closed' AND launch_event_id IS NULL)
        OR NOT EXISTS (SELECT FROM app.ai_runner_binding WHERE id=binding.id AND desired_state='stopped')
        OR NOT EXISTS (SELECT FROM app.controller_grant WHERE id=grant_id AND state='revoked')
        THEN RAISE EXCEPTION 'Stop left a preparation behind %',response; END IF;
      previous_room := lobby.id;
      response := app.set_event_ready(ev,true);
      IF response#>>'{data,countdownEndsAt}' IS NULL THEN RAISE EXCEPTION 'Retry did not arm countdown %',response; END IF;
      UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=ev;
      response := app.start_event(ev);
      IF response#>>'{data,state}' IS DISTINCT FROM 'preparing'
        OR app.start_room_match(lobby.id,lobby.revision,pin,legality,proof,inputs,gen_random_uuid())->>'status' IS DISTINCT FROM 'fail'
        THEN RAISE EXCEPTION 'Stale room interfered with retry %',response; END IF;
      CONTINUE;
    END IF;
    response := app.start_room_match(lobby.id,lobby.revision,pin,legality,proof,inputs,request_id);
    IF response->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS (
      SELECT FROM app.match m JOIN app.match_seat s ON s.match_id=m.id
      WHERE m.room_id=lobby.id AND m.mode='collection' AND m.accepted_release_id=pin
        AND s.controller_kind='ai' AND s.source_revision_id=bot.deck_revision_id
    ) THEN RAISE EXCEPTION 'Reservation failed %',response; END IF;
    accepted := app.start_room_match(lobby.id,lobby.revision,pin,legality,proof,inputs,request_id);
    IF accepted IS DISTINCT FROM response
      OR NOT EXISTS (SELECT FROM app.event WHERE id=ev AND state='running' AND started_at IS NOT NULL)
      OR (SELECT count(*) FROM app.match WHERE event_id=ev) <> 1
      OR app.provision_event_backing_room(ev,profile,legality,pin)#>>'{data,phase}' IS DISTINCT FROM 'reserved'
      THEN RAISE EXCEPTION 'Reservation did not replay idempotently %',accepted; END IF;
    response := app.start_event(ev);
    IF response#>>'{data,state}' IS DISTINCT FROM 'running'
      OR response#>>'{data,playMode}' IS DISTINCT FROM 'collection'
      OR response#>>'{data,hasAi}' IS DISTINCT FROM 'true'
      OR response#>>'{data,hostFeeCreditedCoins}' IS DISTINCT FROM '0'
      THEN RAISE EXCEPTION 'Host retry lost launch metadata %',response; END IF;
    PERFORM app.finish_free_player_match((SELECT id FROM app.match WHERE event_id=ev));
    IF NOT app.account_has_active_sync_event(host)
      OR NOT EXISTS (SELECT FROM app.event WHERE id=ev AND state='running')
      THEN RAISE EXCEPTION 'Unfinished match lost its lobby'; END IF;
    SELECT reserved_game_id INTO STRICT waiting_game FROM app.match WHERE event_id=ev;
    -- The reserving host can disconnect before it finalizes the opening.
    UPDATE app.event SET started_at=statement_timestamp()-interval '6 minutes' WHERE id=ev;
    PERFORM app.reconcile_event_openings(20);
    IF NOT EXISTS (SELECT FROM app.match_spectator_policy p JOIN app.match m ON p.match_id=m.id WHERE m.event_id=ev)
      THEN RAISE EXCEPTION 'Orphaned opening was not finalized'; END IF;
    IF NOT EXISTS (SELECT FROM app.opening_wait WHERE game_id=waiting_game
                   AND deadline_at BETWEEN statement_timestamp()+interval '2 minutes' AND clock_timestamp()+interval '2 minutes')
      OR EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=waiting_game)
      OR EXISTS (SELECT FROM app.match_clock c JOIN app.match_seat s ON s.id=c.match_seat_id
                 JOIN app.match m ON m.id=s.match_id WHERE m.event_id=ev AND NOT c.paused)
      THEN RAISE EXCEPTION 'Game or clock started before the human loaded'; END IF;
    -- The worker cleans up even if the host never reports a single byte.
    BEGIN
      UPDATE app.opening_wait SET deadline_at=statement_timestamp() WHERE game_id=waiting_game;
      PERFORM app.read_pending_native_openings(20);
      IF NOT EXISTS (SELECT FROM app.game WHERE id=waiting_game AND state='canceled')
        OR app.account_has_active_sync_event(host)
        OR app.read_room_game(lobby.id)#>>'{data,game,state}' IS DISTINCT FROM 'canceled'
        OR app.opening_load_status(waiting_game,100)->>'canceled' IS DISTINCT FROM 'true'
        OR EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=waiting_game)
        THEN RAISE EXCEPTION 'Timeout left a live game or event'; END IF;
      SET CONSTRAINTS ALL IMMEDIATE;
      RAISE EXCEPTION USING ERRCODE='SW999', MESSAGE='discard timeout';
    EXCEPTION WHEN SQLSTATE 'SW999' THEN NULL;
    END;
    PERFORM app.opening_load_status(waiting_game,100);
    -- Even an immediate decision must wait for the new match grant. No AI
    -- runner can deliver it while this transaction is still uncommitted.
    SELECT * INTO STRICT opening FROM app.native_opening_selection WHERE game_id=waiting_game;
    IF opening.first_id IS NULL THEN
      PERFORM app.native_opening_seat_choice(opening.chooser_id,opening.game_id,true,NULL,NULL);
    END IF;
    IF NOT EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=opening.game_id AND first_id IS NOT NULL)
      OR app.read_native_opening_material(opening.game_id) IS DISTINCT FROM '{"ready":false}'::jsonb
      THEN RAISE EXCEPTION 'Opening raced undelivered match grant'; END IF;
    -- A short discovery gap must not kill a match. A persistently missing
    -- worker cannot hold either seat once every human choice is resolved.
    UPDATE app.event_worker_lease SET seen_at=clock_timestamp()-interval '1 minute';
    PERFORM app.reconcile_event_openings(20);
    IF NOT EXISTS (SELECT FROM app.game WHERE id=waiting_game AND state='reserved')
      THEN RAISE EXCEPTION 'Temporary worker outage canceled a valid reservation'; END IF;
    UPDATE app.event_worker_lease SET seen_at=clock_timestamp()-interval '6 minutes';
    PERFORM app.reconcile_event_openings(20);
    IF EXISTS (SELECT FROM app.game WHERE id=waiting_game AND state='reserved')
      OR app.account_has_active_sync_event(host)
      THEN RAISE EXCEPTION 'Missing worker stranded a table'; END IF;
  END LOOP;
  SET CONSTRAINTS ALL IMMEDIATE;
END $test$;
ROLLBACK;
