-- Rollback-only policy matrix. Run the installed function body against isolated
-- session fixtures. The two stubs model upstream identity and source reads only.
BEGIN;
CREATE TEMP TABLE account(id uuid, auth_subject uuid, state text, sign_in_method text);
CREATE TEMP TABLE game(id uuid, match_id uuid);
CREATE TEMP TABLE match(id uuid, competitive boolean, host_id uuid, state text, event_id uuid);
CREATE TEMP TABLE match_seat(id uuid, match_id uuid, controller_kind text, account_id uuid, sponsor_id uuid, seat_index int);
CREATE TEMP TABLE event(id uuid, host_account_id uuid, host_is_spectator boolean, is_ranked boolean);
CREATE TEMP TABLE event_participant(event_id uuid, account_id uuid, dropped boolean);
CREATE TEMP TABLE match_spectator_policy(match_id uuid, allow_spectators boolean, delay_seconds int, reveal_hands_after_delay boolean, broadcast_overlay_enabled boolean DEFAULT true);
CREATE TEMP TABLE swiss_pairing(match_id uuid, tournament_id uuid);
CREATE TEMP TABLE swiss_tournament(id uuid, created_by uuid);
CREATE FUNCTION pg_temp.current_account_id() RETURNS uuid LANGUAGE sql AS $$
  SELECT id FROM pg_temp.account
$$;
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
  IF has_function_privilege('authenticated','app.match_viewing_policy(uuid,uuid)','EXECUTE') THEN
    RAISE EXCEPTION 'internal policy exposed';
  END IF;
  EXECUTE replace(pg_get_functiondef('app.match_viewing_policy(uuid,uuid)'::regprocedure),'app.','pg_temp.');
  EXECUTE replace(pg_get_functiondef('app.read_spectator_stream_window(uuid)'::regprocedure),'app.','pg_temp.');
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
  IF response#>>'{data,through}' IS DISTINCT FROM '2' OR response#>>'{data,revealHands}' IS DISTINCT FROM 'false' THEN
    RAISE EXCEPTION 'ranked matches cannot reveal hands';
  END IF;
  UPDATE pg_temp.match SET event_id=gen_random_uuid();
  INSERT INTO pg_temp.event SELECT event_id,spectator,true,true FROM pg_temp.match;
  UPDATE pg_temp.match_spectator_policy SET delay_seconds=0;
  response := pg_temp.read_spectator_stream_window(room);
  IF response#>>'{data,delaySeconds}' IS DISTINCT FROM '180'
    OR response#>>'{data,revealHandsAfterDelay}' IS DISTINCT FROM 'false'
    OR pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)#>>'{data,revealHands}' IS DISTINCT FROM 'false' THEN
    RAISE EXCEPTION 'ranked host must use the ordinary ranked window';
  END IF;
  UPDATE pg_temp.match SET competitive=false;
  -- A ranked event remains protected even if the individual match flag is unset.
  DELETE FROM pg_temp.match_spectator_policy;
  response := pg_temp.read_spectator_stream_window(room);
  IF response#>>'{data,delaySeconds}' IS DISTINCT FROM '180'
    OR pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)#>>'{data,revealHands}' IS DISTINCT FROM 'false' THEN
    RAISE EXCEPTION 'ranked event host bypassed the delay or saw hands';
  END IF;
  UPDATE pg_temp.event SET is_ranked=false;
  IF pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)#>>'{data,revealHands}' IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'casual host view unavailable';
  END IF;
  INSERT INTO pg_temp.match_spectator_policy VALUES(room,true,0,false);
  UPDATE pg_temp.event SET is_ranked=false, host_account_id=player;
  UPDATE pg_temp.match_spectator_policy SET reveal_hands_after_delay=false;
  response := pg_temp.read_spectator_stream_window(room);
  IF response#>>'{data,delaySeconds}' IS DISTINCT FROM '0'
    OR response#>>'{data,revealHandsAfterDelay}' IS DISTINCT FROM 'true'
    OR pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)#>>'{data,revealHands}' IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'casual spectators share hand visibility';
  END IF;
  UPDATE pg_temp.match_spectator_policy SET allow_spectators=false;
  IF pg_temp.read_spectator_stream_window(room)->>'status' IS DISTINCT FROM 'fail'
    OR pg_temp.read_native_spectator_access(subject,session_key,game_key,ctx)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'disabled table disclosed';
  END IF;
  UPDATE pg_temp.match_spectator_policy SET allow_spectators=true;
  IF pg_temp.read_spectator_stream_window(room)->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'enabled table unavailable';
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
