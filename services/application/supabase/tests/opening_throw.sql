-- Rollback-only on seeded local Supabase with the authority helpers from
-- services/application/tests/bootstrap.sql installed inside this transaction.
-- For managed Auth, the fixture's mfa_amr_claims insert must also supply
-- id, created_at and updated_at (gen_random_uuid(), now(), now()).
BEGIN;
DO $test$
DECLARE
  actors uuid[] := ARRAY[gen_random_uuid(), gen_random_uuid(), gen_random_uuid()];
  players uuid[] := ARRAY[gen_random_uuid(), gen_random_uuid(), gen_random_uuid()];
  seats uuid[] := ARRAY[gen_random_uuid(), gen_random_uuid()];
  series uuid := gen_random_uuid();
  game_one uuid := gen_random_uuid();
  profile uuid;
  source app.deck;
  payload jsonb;

BEGIN
  IF has_function_privilege('anon', 'app.opening_throw_status(uuid,boolean)', 'EXECUTE') OR
     NOT has_function_privilege('authenticated', 'app.opening_throw_status(uuid,boolean)', 'EXECUTE') THEN
    RAISE EXCEPTION 'unexpected opening throw permissions';
  END IF;

  IF has_function_privilege('anon', 'app.opening_load_status(uuid,integer)', 'EXECUTE') OR
     NOT has_function_privilege('authenticated', 'app.opening_load_status(uuid,integer)', 'EXECUTE') OR
     has_function_privilege('authenticated', 'app.expire_table_load(uuid)', 'EXECUTE') OR
     has_table_privilege('authenticated', 'app.opening_wait', 'SELECT, INSERT, UPDATE, DELETE') OR
     has_table_privilege('authenticated', 'app.opening_load', 'SELECT, INSERT, UPDATE, DELETE') THEN
    RAISE EXCEPTION 'unexpected opening load permissions';
  END IF;

  FOR i IN 1..3 LOOP
    INSERT INTO auth.users(id) VALUES(actors[i]);
    PERFORM test_fixture.seed_auth_authority(actors[i], gen_random_uuid());
    INSERT INTO app.account(id, auth_subject, username, sign_in_method, created_at, state)
      VALUES(players[i], actors[i], 'Bo3'||left(md5(actors[i]::text),12), 'email_code', now(), 'active');
  END LOOP;
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE revision_ref='standard-ranked-bo3-v1';
  SELECT d.* INTO STRICT source FROM app.deck d JOIN app.format f ON f.id=d.format_id
    WHERE f.key='standard' AND d.source_kind='system_pool' AND d.current_revision_id IS NOT NULL
    ORDER BY d.id LIMIT 1;

  -- Arrange a match without provisioning an entire runtime catalogue.
  SET LOCAL session_replication_role=replica;
  INSERT INTO app.match(id, format_id, profile_id, legality_revision_id, mode, competitive,
                        structure, state, revision, host_id, reserved_game_id, started_at,
                        accepted_release_id, admission_qualification_ref)
    VALUES(series, source.format_id, profile, (SELECT id FROM app.legality_revision LIMIT 1), 'collection', true,
           'bo3', 'ready', 2, players[1], game_one, now(), (SELECT id FROM app.qualified_release LIMIT 1), 'test');
  FOR i IN 1..2 LOOP
    INSERT INTO app.match_seat(id, match_id, seat_index, controller_kind, account_id,
                               source_revision_id, deck_snapshot_ref, deck_accepted_at)
      VALUES(seats[i], series, i-1, 'human', players[i], source.current_revision_id, 'test', now());
  END LOOP;
  INSERT INTO app.game(id, match_id, game_index, state, accepted_revision)
    VALUES(game_one, series, 0, 'reserved', 0);
  INSERT INTO app.command_receipt(principal_key,request_ref,scope,target_ref,payload_hash,state,result_ref,response_payload)
    SELECT 'admission:'||series,gen_random_uuid()::text,'match_decks_v1',series::text,'test','accepted','test',
      jsonb_build_object('status','success','data',jsonb_build_object('releaseId',accepted_release_id,
        'qualificationRef',admission_qualification_ref))
    FROM app.match WHERE id=series;
  INSERT INTO app.opening_wait(game_id) VALUES(game_one);
  SET LOCAL session_replication_role=origin;

  FOR i IN 1..3 LOOP
    PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[i])::text, true);
    SET LOCAL ROLE authenticated;
    IF app.opening_load_status(game_one, -1) IS NOT NULL OR
       app.opening_load_status(game_one, 101) IS NOT NULL OR
       app.opening_load_status(gen_random_uuid(), 50) IS NOT NULL THEN
      RAISE EXCEPTION 'invalid progress or game accepted';
    END IF;
    PERFORM app.opening_load_status(game_one, 70);
    payload := app.opening_load_status(game_one, 20);
    IF i = 3 THEN
      IF payload IS NOT NULL THEN RAISE EXCEPTION 'nonparticipant saw progress'; END IF;
    ELSIF payload->>'viewer' IS DISTINCT FROM seats[i]::text OR
      payload->'progress'->>seats[i]::text IS DISTINCT FROM '70' OR
      (i=2 AND payload->'progress'->>seats[1]::text IS DISTINCT FROM '100') THEN
      RAISE EXCEPTION 'wrong seat, lost peer progress or regressed';
    END IF;
    PERFORM app.opening_load_status(game_one, 100);
    IF i=1 AND app.opening_throw_status(game_one, true) IS NOT NULL THEN
      RAISE EXCEPTION 'allowed a throw before all seats loaded';
    END IF;
    RESET ROLE;
    IF i=1 THEN
      payload := app.read_my_active_session()#>'{data,activeMatch,opening}';
      IF NOT coalesce(payload @> '{"preparing":true,"yourChoice":false,"chooserSeatId":null,"firstSeatId":null}',false)
        OR payload->'rollRounds' <> '[]'::jsonb OR jsonb_array_length(payload->'seats') <> 2
        THEN RAISE EXCEPTION 'missing preparing session %',payload; END IF;
      PERFORM app.ensure_native_opening_selection(game_one);
      IF EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=game_one)
        OR EXISTS (SELECT FROM app.native_entropy_seed WHERE game_id=game_one)
        THEN RAISE EXCEPTION 'opening started with a missing player'; END IF;
      -- Try the timeout branch with one ready player, then roll it back
      -- so the same two players can exercise the successful opening.
      BEGIN
        UPDATE app.opening_wait SET deadline_at=clock_timestamp() WHERE game_id=game_one;
        PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[2])::text, true);
        payload := app.opening_load_status(game_one, 100);
        IF payload->>'canceled' IS DISTINCT FROM 'true'
          OR NOT EXISTS (SELECT FROM app.game WHERE id=game_one AND state='canceled')
          OR NOT EXISTS (SELECT FROM app.match_result WHERE match_id=series AND outcome='no_contest'
                         AND rank_sequence IS NULL AND ranking_format_id IS NULL
                         AND cardinality(winner_seat_ids)=0 AND cardinality(final_game_ids)=0)
          OR EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=game_one)
          THEN RAISE EXCEPTION 'late arrival started or scored the match'; END IF;
        PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[1])::text, true);
        IF app.opening_load_status(game_one, 100)->>'canceled' IS DISTINCT FROM 'true'
          THEN RAISE EXCEPTION 'ready player missed cancellation'; END IF;
        SET CONSTRAINTS ALL IMMEDIATE;
        RAISE EXCEPTION USING ERRCODE='SW999', MESSAGE='discard timeout';
      EXCEPTION WHEN SQLSTATE 'SW999' THEN NULL;
      END;
      -- A previously loaded player who has since gone away cannot release
      -- a late peer. Reconnection can still complete the same reservation.
      BEGIN
        UPDATE app.opening_load SET ready_until=clock_timestamp() WHERE game_id=game_one AND seat_id=seats[1];
        PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[2])::text, true);
        payload := app.opening_load_status(game_one, 100);
        IF payload->'progress' ? seats[1]::text OR EXISTS (
          SELECT FROM app.native_opening_selection WHERE game_id=game_one
        ) THEN RAISE EXCEPTION 'stale readiness released the table'; END IF;
        PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[1])::text, true);
        PERFORM app.opening_load_status(game_one, 100);
        IF NOT EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=game_one)
          THEN RAISE EXCEPTION 'reconnection did not complete the table'; END IF;
        RAISE EXCEPTION USING ERRCODE='SW999', MESSAGE='discard reconnect';
      EXCEPTION WHEN SQLSTATE 'SW999' THEN NULL;
      END;
      -- The slower player arrives in the final second of the window.
      UPDATE app.opening_wait SET deadline_at=clock_timestamp()+interval '1 second' WHERE game_id=game_one;
    ELSIF i=2 AND NOT EXISTS (
      SELECT FROM app.opening_wait w JOIN app.native_opening_selection o USING(game_id)
      WHERE w.game_id=game_one AND w.released_at < w.deadline_at
        AND o.choice_expires_at >= w.released_at + interval '120 seconds'
        AND jsonb_array_length(o.roll_rounds)>0 AND o.first_id IS NULL
    ) THEN RAISE EXCEPTION 'last report did not start a fresh opening'; END IF;
  END LOOP;
  FOR i IN 1..3 LOOP
    PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[i])::text, true);
    SET LOCAL ROLE authenticated;
    payload := app.opening_throw_status(game_one, false);
    IF i=1 AND payload->'thrown' IS DISTINCT FROM '[]'::jsonb THEN
      RAISE EXCEPTION 'reading released a die';
    ELSIF i=2 AND payload->'thrown' IS DISTINCT FROM jsonb_build_array(seats[1]) THEN
      RAISE EXCEPTION 'other player did not see the first throw';
    END IF;
    PERFORM app.opening_throw_status(game_one, true);
    payload := app.opening_throw_status(game_one, true);
    RESET ROLE;
    IF i=3 THEN
      IF payload IS NOT NULL THEN RAISE EXCEPTION 'nonparticipant saw rolls'; END IF;
    ELSIF payload->>'viewer' IS DISTINCT FROM seats[i]::text OR
      jsonb_array_length(payload->'thrown') IS DISTINCT FROM i OR
      NOT (payload->'thrown' ? seats[i]::text) THEN
      RAISE EXCEPTION 'throw was duplicated or assigned to another seat';
    END IF;
  END LOOP;
  UPDATE app.native_opening_selection SET first_id=seats[1] WHERE game_id=game_one;
  PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[1])::text, true);
  IF app.opening_throw_status(game_one, true) IS NOT NULL THEN
    RAISE EXCEPTION 'accepted a throw after the choice';
  END IF;
  IF app.opening_load_status(game_one, 100) IS NOT NULL THEN
    RAISE EXCEPTION 'accepted progress after the choice';
  END IF;
END $test$;
ROLLBACK;
