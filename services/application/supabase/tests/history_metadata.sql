-- Exercise the installed metadata query against isolated player and spectator seats.
BEGIN;
CREATE TEMP TABLE viewer (actor uuid, allowed uuid);
CREATE TEMP TABLE match AS SELECT * FROM app.match WITH NO DATA;
CREATE TEMP TABLE match_seat AS SELECT * FROM app.match_seat WITH NO DATA;
CREATE TEMP TABLE match_result AS SELECT * FROM app.match_result WITH NO DATA;
CREATE TEMP TABLE competitive_result AS SELECT * FROM app.competitive_result WITH NO DATA;
CREATE TEMP TABLE deck AS SELECT * FROM app.deck WITH NO DATA;
CREATE TEMP TABLE deck_revision AS SELECT * FROM app.deck_revision WITH NO DATA;

CREATE FUNCTION pg_temp.current_account_id() RETURNS uuid LANGUAGE sql AS $$
  SELECT actor FROM pg_temp.viewer
$$;
CREATE FUNCTION pg_temp.can_read_match(uuid) RETURNS boolean LANGUAGE sql AS $$
  SELECT allowed = $1 FROM pg_temp.viewer
$$;

DO $test$
DECLARE
  rpc regprocedure := 'app.read_match_metadata(uuid)'::regprocedure;
  player uuid := gen_random_uuid();
  opponent uuid := gen_random_uuid();
  room uuid := gen_random_uuid();
  first_seat uuid := gen_random_uuid();
  own_seat uuid := gen_random_uuid();
  deck_id uuid := gen_random_uuid();
  revision uuid := gen_random_uuid();
  result_id uuid := gen_random_uuid();
  response jsonb;
BEGIN
  IF has_function_privilege('anon', rpc, 'EXECUTE')
     OR NOT has_function_privilege('authenticated', rpc, 'EXECUTE') THEN
    RAISE EXCEPTION 'match metadata permissions changed';
  END IF;
  EXECUTE replace(pg_get_functiondef('app.my_match_deck_name(uuid)'::regprocedure), 'app.', 'pg_temp.');
  EXECUTE replace(pg_get_functiondef(rpc), 'app.', 'pg_temp.');

  INSERT INTO pg_temp.viewer VALUES(player, room);
  INSERT INTO pg_temp.match(id) VALUES(room);
  INSERT INTO pg_temp.deck(id, account_id, name) VALUES(deck_id, player, 'Foundations');
  INSERT INTO pg_temp.deck_revision(id, deck_id) VALUES(revision, deck_id);
  INSERT INTO pg_temp.match_seat(id, match_id, controller_kind, seat_index, account_id, source_revision_id)
  VALUES(first_seat, room, 'human', 0, opponent, NULL), (own_seat, room, 'human', 1, player, revision);
  INSERT INTO pg_temp.match_result(id, match_id) VALUES(result_id, room);
  INSERT INTO pg_temp.competitive_result(account_id, match_result_id, rating_before, rating_delta, rating_after)
  VALUES(player, result_id, 1000, 16, 1016), (opponent, result_id, 1000, -16, 984);

  response := pg_temp.read_match_metadata(room)->'data';
  IF response->>'ownSeatId' IS DISTINCT FROM own_seat::text
     OR response->>'ownDeckName' IS DISTINCT FROM 'Foundations'
     OR response->'ownRating' IS DISTINCT FROM '{"before":"1000","delta":"16","after":"1016"}'::jsonb
  THEN RAISE EXCEPTION 'missing or incorrect participant metadata'; END IF;

  UPDATE pg_temp.viewer SET actor = gen_random_uuid();
  response := pg_temp.read_match_metadata(room)->'data';
  IF response->>'ownSeatId' IS DISTINCT FROM first_seat::text
     OR response->>'ownDeckName' IS NOT NULL OR response->>'ownRating' IS NOT NULL
  THEN RAISE EXCEPTION 'spectator must have orientation only'; END IF;

  UPDATE pg_temp.viewer SET allowed = gen_random_uuid();
  IF pg_temp.read_match_metadata(room)->>'status' IS DISTINCT FROM 'fail'
  THEN RAISE EXCEPTION 'unavailable match disclosed'; END IF;
END $test$;
ROLLBACK;
