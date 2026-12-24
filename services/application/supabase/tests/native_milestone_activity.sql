-- Run as the migration owner. Exercise receipt attribution without touching live games.
BEGIN;
CREATE TEMP TABLE game (id uuid, match_id uuid);
CREATE TEMP TABLE match_seat (id uuid, match_id uuid, controller_kind text, account_id uuid);
CREATE TEMP TABLE command_receipt (
  id uuid, principal_key text, scope text, target_ref text, state text,
  normalized_source jsonb, payload_hash text, account_id uuid
);
DO $test$
DECLARE
  fn text := pg_get_functiondef('app.native_activity_metric_v1(jsonb,jsonb,uuid,text)'::regprocedure);
  game_key uuid := gen_random_uuid();
  match_key uuid := gen_random_uuid();
  request_key uuid := gen_random_uuid();
  seat uuid := gen_random_uuid();
  account uuid := gen_random_uuid();
  original jsonb := '{"action":{"kind":"play-land"}}';
  land jsonb := jsonb_build_object('kind','native:land-play','accountId',account,
    'revision','native-milestone-v1','value','1','eventIndex','0');
  extra jsonb := land || '{"kind":"native:nonbasic-land-play"}';
  frame jsonb := jsonb_build_object('facts',jsonb_build_array(land,extra));
  invalid jsonb;
BEGIN
  IF position('app.native_activity_metric_v1(' in pg_get_functiondef(
    'app.apply_accept_host_candidate(uuid,uuid,text,numeric,numeric,uuid,jsonb)'::regprocedure)) = 0
    OR position('app.native_activity_metric_v1(' in pg_get_functiondef(
    'app.check_native_creator_frame(uuid)'::regprocedure)) = 0 THEN
    RAISE EXCEPTION 'acceptance and replay must both check native metrics';
  END IF;
  IF pg_get_functiondef('app.submit_native_player_command(uuid,uuid,uuid,numeric,text,jsonb,jsonb)'::regprocedure)
    !~ $gate$IF\s+p_prepared->'candidate'->>'eventSchemaRevision'\s+IN\s*\(\s*'native-transition-land-play-v1'\s*,\s*'native-transition-activity-v1'\s*\)\s+THEN$gate$ THEN
    RAISE EXCEPTION 'pending activity receipt must be stored before validation';
  END IF;
  EXECUTE replace(replace(replace(replace(fn, 'app.native_activity_metric_v1', 'pg_temp.native_activity_metric_v1'),
    'app.command_receipt', 'pg_temp.command_receipt'), 'app.game ', 'pg_temp.game '), 'app.match_seat', 'pg_temp.match_seat');
  INSERT INTO pg_temp.game VALUES (game_key, match_key);
  INSERT INTO pg_temp.match_seat VALUES (seat, match_key, 'human', account);
  INSERT INTO pg_temp.command_receipt VALUES (request_key,'native-seat:' || seat,'native_player_v1',
    game_key::text,'pending',jsonb_build_object('actorSeatId',seat,'original',original,
      'prepared',jsonb_build_object('candidate',frame)),
    app.auth_json_hash(jsonb_build_object('actorSeatId',seat,'original',original)), account);

  IF pg_temp.native_activity_metric_v1(land, frame, game_key, request_key::text) IS NOT TRUE
    OR pg_temp.native_activity_metric_v1(extra, frame, game_key, request_key::text) IS NOT TRUE
    OR pg_temp.native_activity_metric_v1('{"kind":"native:cast-red-or-green","revision":"native-cast-colors-v1"}',
      frame,game_key,request_key::text) IS NOT TRUE
    OR pg_temp.native_activity_metric_v1(land || '{"kind":"native:cast-card:sol-ring"}',
      frame,game_key,request_key::text) IS NOT TRUE THEN
    RAISE EXCEPTION 'valid native activity rejected';
  END IF;
  UPDATE pg_temp.command_receipt SET state='accepted';
  IF pg_temp.native_activity_metric_v1(land, frame, game_key, request_key::text) IS NOT TRUE THEN
    RAISE EXCEPTION 'accepted original failed replay';
  END IF;
  FOREACH invalid IN ARRAY ARRAY[
    land || '{"value":"2"}', land || '{"revision":"native-cast-colors-v1"}',
    land || '{"kind":"native:cast-red-or-green"}', land || '{"kind":"native:invented"}',
    land || '{"kind":"native:cast-card:--"}', land || jsonb_build_object('accountId',gen_random_uuid())
  ] LOOP
    IF pg_temp.native_activity_metric_v1(invalid,frame,game_key,request_key::text) IS TRUE THEN
      RAISE EXCEPTION 'invalid activity accepted: %', invalid;
    END IF;
  END LOOP;
  IF pg_temp.native_activity_metric_v1(land,frame || '{"extra":true}',game_key,request_key::text) IS TRUE THEN
    RAISE EXCEPTION 'different prepared candidate accepted';
  END IF;
  UPDATE pg_temp.command_receipt SET normalized_source=jsonb_set(normalized_source,
    '{prepared,candidate,facts}',jsonb_build_array(extra));
  IF pg_temp.native_activity_metric_v1(extra,jsonb_build_object('facts',jsonb_build_array(extra)),
    game_key,request_key::text) IS TRUE THEN
    RAISE EXCEPTION 'nonbasic land without a base land play accepted';
  END IF;
  UPDATE pg_temp.command_receipt SET normalized_source=jsonb_set(normalized_source,'{prepared,candidate}',frame);
  UPDATE pg_temp.command_receipt SET normalized_source=jsonb_set(normalized_source,'{original,action,kind}','"pass"'),
    payload_hash=app.auth_json_hash(jsonb_build_object('actorSeatId',seat,'original','{"action":{"kind":"pass"}}'::jsonb));
  IF pg_temp.native_activity_metric_v1(land,frame,game_key,request_key::text) IS TRUE THEN
    RAISE EXCEPTION 'unrelated original accepted';
  END IF;
  UPDATE pg_temp.command_receipt SET normalized_source=jsonb_set(normalized_source,'{original}',original),
    payload_hash=app.auth_json_hash(jsonb_build_object('actorSeatId',seat,'original',original)),
    account_id=gen_random_uuid();
  IF pg_temp.native_activity_metric_v1(land,frame,game_key,request_key::text) IS TRUE THEN
    RAISE EXCEPTION 'wrong player credited';
  END IF;
  UPDATE pg_temp.command_receipt SET account_id=account;
  UPDATE pg_temp.match_seat SET controller_kind='ai';
  IF pg_temp.native_activity_metric_v1(land,frame,game_key,request_key::text) IS TRUE THEN
    RAISE EXCEPTION 'bot credited';
  END IF;
END
$test$;
ROLLBACK;
