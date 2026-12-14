-- Rollback-only policy matrix. Run the installed function body against isolated
-- session fixtures. The two stubs model upstream identity and source reads only.
BEGIN;
CREATE TEMP TABLE account(id uuid, auth_subject uuid, state text, sign_in_method text);
CREATE TEMP TABLE game(id uuid, match_id uuid);
CREATE TEMP TABLE match(id uuid, competitive boolean, host_id uuid, state text, event_id uuid);
CREATE TEMP TABLE match_seat(id uuid, match_id uuid, controller_kind text, account_id uuid, sponsor_id uuid, seat_index int);
CREATE TEMP TABLE event(id uuid, host_account_id uuid, host_is_spectator boolean);
CREATE TEMP TABLE event_participant(event_id uuid, account_id uuid, dropped boolean);
CREATE TEMP TABLE match_spectator_policy(match_id uuid, allow_spectators boolean, delay_seconds int, reveal_hands_after_delay boolean);
CREATE TEMP TABLE game_event(game_id uuid, context_id uuid, sequence numeric, accepted_at timestamptz);
CREATE FUNCTION pg_temp.read_auth_session_authority(uuid,uuid) RETURNS jsonb LANGUAGE sql AS $$
  SELECT CASE WHEN $2 IS NOT NULL THEN '{"method":"email_code"}'::jsonb END
$$;
CREATE FUNCTION pg_temp.read_native_actor_source(jsonb,uuid,uuid) RETURNS jsonb LANGUAGE sql AS $$
  SELECT jsonb_build_object('status','success','data',jsonb_build_object(
    'actor',$1,'source',jsonb_build_object('lastEventSequence','2')))
$$;
DO $test$
DECLARE
  rpc regprocedure := 'app.read_native_spectator_access(uuid,uuid,uuid,uuid)'::regprocedure;
  subject uuid := gen_random_uuid();
  session_key uuid := gen_random_uuid();
  spectator uuid := gen_random_uuid();
  player uuid := gen_random_uuid();
  room uuid := gen_random_uuid();
  game_key uuid := gen_random_uuid();
  ctx uuid := gen_random_uuid();
  response jsonb;
BEGIN
  IF has_function_privilege('authenticated',rpc,'EXECUTE') OR has_function_privilege('anon',rpc,'EXECUTE')
    OR NOT has_function_privilege('service_role',rpc,'EXECUTE') THEN
    RAISE EXCEPTION 'spectator service boundary';
  END IF;
  EXECUTE replace(pg_get_functiondef(rpc),'app.','pg_temp.');
  INSERT INTO pg_temp.account VALUES (spectator,subject,'active','email_code');
  INSERT INTO pg_temp.game VALUES (game_key,room);
  INSERT INTO pg_temp.match VALUES (room,true,player,'active',NULL);
  INSERT INTO pg_temp.match_seat VALUES (gen_random_uuid(),room,'human',player,NULL,0);
  IF pg_temp.read_native_spectator_access(subject,NULL,game_key,ctx)#>>'{data,session}' IS DISTINCT FROM 'unauthorized'
    OR pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'missing session or policy';
  END IF;
  INSERT INTO pg_temp.match_spectator_policy VALUES(room,true,0,false);
  INSERT INTO pg_temp.game_event VALUES
    (game_key,ctx,0,now()),(game_key,ctx,1,now()),(game_key,ctx,2,now());
  IF pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'no aged snapshot is available';
  END IF;
  UPDATE pg_temp.game_event SET accepted_at=now()-interval '210 seconds' WHERE sequence IN (0,2);
  response := pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx);
  IF response#>>'{data,through}' IS DISTINCT FROM '0' OR response#>>'{data,revealHands}' IS DISTINCT FROM 'false'
    OR response#>>'{data,orientation,actor,accountId}' IS DISTINCT FROM player::text
    OR response#>>'{data,spectatorAccountId}' IS DISTINCT FROM spectator::text THEN
    RAISE EXCEPTION 'contiguous delayed prefix and independent viewer authority';
  END IF;
  UPDATE pg_temp.match_spectator_policy SET delay_seconds=300, reveal_hands_after_delay=true;
  IF pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'longer delay bypassed';
  END IF;
  UPDATE pg_temp.game_event SET accepted_at=now()-interval '400 seconds';
  response := pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx);
  IF response#>>'{data,through}' IS DISTINCT FROM '2' OR response#>>'{data,revealHands}' IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'authorized aged hand visibility';
  END IF;
  UPDATE pg_temp.match_seat SET account_id=spectator;
  IF pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'seated participant access';
  END IF;
  UPDATE pg_temp.match_seat SET controller_kind='ai',account_id=NULL;
  UPDATE pg_temp.match SET competitive=false,host_id=spectator;
  UPDATE pg_temp.game_event SET accepted_at=now();
  response := pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx);
  IF response#>>'{data,through}' IS DISTINCT FROM '2' OR response#>>'{data,revealHands}' IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'authorized all-AI host';
  END IF;
END $test$;
ROLLBACK;
