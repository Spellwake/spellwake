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
