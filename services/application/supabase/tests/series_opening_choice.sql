-- Rollback-only on seeded local Supabase with the authority helpers from
-- services/application/tests/bootstrap.sql installed inside this transaction.
BEGIN;
DO $test$
DECLARE
  actors uuid[] := ARRAY[gen_random_uuid(), gen_random_uuid(), gen_random_uuid()];
  players uuid[] := ARRAY[gen_random_uuid(), gen_random_uuid(), gen_random_uuid()];
  seats uuid[] := ARRAY[gen_random_uuid(), gen_random_uuid()];
  series uuid := gen_random_uuid();
  game_one uuid := gen_random_uuid();
  game_two uuid := gen_random_uuid();
  profile uuid;
  source app.deck;
  payload jsonb;
  opening jsonb;
BEGIN
  IF has_function_privilege('anon', 'app.read_my_active_session()', 'EXECUTE') OR
     NOT has_function_privilege('authenticated', 'app.read_my_active_session()', 'EXECUTE') THEN
    RAISE EXCEPTION 'unexpected session permissions';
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
                        structure, state, revision, host_id, reserved_game_id, started_at)
    VALUES(series, source.format_id, profile, gen_random_uuid(), 'collection', true,
           'bo3', 'ready', 2, players[1], game_one, now());
  FOR i IN 1..2 LOOP
    INSERT INTO app.match_seat(id, match_id, seat_index, controller_kind, account_id,
                               source_revision_id, deck_snapshot_ref, deck_accepted_at)
      VALUES(seats[i], series, i-1, 'human', players[i], source.current_revision_id, 'test', now());
  END LOOP;
  INSERT INTO app.game(id, match_id, game_index, state, accepted_revision)
    VALUES(game_one, series, 0, 'reserved', 0);
  INSERT INTO app.native_opening_selection(game_id, chooser_id, rolls, roll_rounds)
    VALUES(game_one, seats[1], ARRAY[19, 13]::smallint[], '[[19,13]]');
  SET LOCAL session_replication_role=origin;

  PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[1])::text, true);
  SET LOCAL ROLE authenticated;
  payload := app.read_my_active_session()#>'{data,activeMatch}';
  RESET ROLE;
  IF payload->>'eventId' IS NOT NULL OR payload#>'{opening,rollRounds}' IS DISTINCT FROM '[[19,13]]'::jsonb
    OR payload#>'{opening,fromPreviousGame}' IS NOT NULL THEN RAISE EXCEPTION 'missing ranked opening'; END IF;

  SET LOCAL session_replication_role=replica;
  UPDATE app.game SET state='completed', accepted_revision=1 WHERE id=game_one;
  INSERT INTO app.game(id, match_id, game_index, state, accepted_revision)
    VALUES(game_two, series, 1, 'reserved', 0);
  UPDATE app.match SET reserved_game_id=game_two WHERE id=series;
  INSERT INTO app.native_opening_selection(game_id, chooser_id) VALUES(game_two, seats[2]);
  SET LOCAL session_replication_role=origin;

  FOR i IN 1..3 LOOP
    PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actors[i])::text, true);
    SET LOCAL ROLE authenticated;
    payload := app.read_my_active_session();
    RESET ROLE;
    opening := payload#>'{data,activeMatch,opening}';
    IF payload->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'session unavailable'; END IF;
    IF i = 3 THEN
      IF opening IS NOT NULL THEN RAISE EXCEPTION 'nonparticipant saw an opening'; END IF;
    ELSIF (opening->>'gameId')::uuid IS DISTINCT FROM game_two OR
        (opening->>'chooserSeatId')::uuid IS DISTINCT FROM seats[2] OR
        (opening->>'yourChoice')::boolean IS DISTINCT FROM (i=2) OR
        opening->'rollRounds' IS DISTINCT FROM '[]'::jsonb OR
        opening->'fromPreviousGame' IS DISTINCT FROM 'true'::jsonb OR
        jsonb_array_length(opening->'seats') IS DISTINCT FROM 2 THEN
      RAISE EXCEPTION 'incorrect next-game choice';
    END IF;
  END LOOP;
END $test$;
ROLLBACK;
