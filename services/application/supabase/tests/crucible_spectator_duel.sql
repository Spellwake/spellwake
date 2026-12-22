-- Rollback-only integration on a migrated database with a populated Crucible
-- bot pool and the auth test_fixture from tests/bootstrap.sql.
BEGIN;
SELECT app.report_event_worker();
DO $spectator$
DECLARE
  subject uuid := gen_random_uuid();
  observer uuid := gen_random_uuid();
  host uuid := gen_random_uuid();
  ev app.event;
  response jsonb;
BEGIN
  IF has_function_privilege('authenticated','app.refresh_player_countdown(app.event,boolean)','EXECUTE')
     OR has_function_privilege('anon','app.crucible_spectator_duel(app.event)','EXECUTE')
     THEN RAISE EXCEPTION 'Internal spectator functions are exposed'; END IF;
  INSERT INTO auth.users(id) VALUES(subject);
  PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');
  INSERT INTO app.event(origin,host_account_id,host_is_spectator,play_mode,title,card_source,
      tournament_structure,table_profile_revision_id,format_id,target_seats,min_seats,
      allow_ai_bots,visibility,state,lobby_expires_at)
    VALUES('player',host,true,'open','Spectator test','constructed','single_match',
      (SELECT id FROM app.table_profile_revision WHERE key='duel_1v1' AND revision_ref='v1'),
      (SELECT id FROM app.format WHERE key='crucible'),2,2,true,'invite_only','lobby',
      now()+interval '30 minutes') RETURNING * INTO ev;
  FOR i IN 0..1 LOOP
    response := app.add_event_ai_bot_seat(ev.id,'normal',NULL,NULL,i);
    IF response->>'status' IS DISTINCT FROM 'success' THEN
      RAISE EXCEPTION 'Could not add bot %: %', i, response;
    END IF;
    IF i=0 AND app.set_event_ready(ev.id,true)->>'status' IS DISTINCT FROM 'fail' THEN
      RAISE EXCEPTION 'Host cannot start an incomplete roster';
    END IF;
  END LOOP;
  IF (SELECT countdown_ends_at FROM app.event WHERE id=ev.id) IS NOT NULL THEN
    RAISE EXCEPTION 'Last bot locked the host out of deck selection';
  END IF;
  INSERT INTO auth.users(id) VALUES(observer);
  PERFORM test_fixture.seed_auth_authority(observer,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(gen_random_uuid(),observer,'Guest'||left(md5(observer::text),12),'email_code',now(),'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(observer)::text,true);
  IF app.set_event_ready(ev.id,true)#>>'{data,participant}' IS DISTINCT FROM 'not seated in this lobby'
     OR (SELECT countdown_ends_at FROM app.event WHERE id=ev.id) IS NOT NULL THEN
    RAISE EXCEPTION 'Non-host spectator could start a duel';
  END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  response := app.set_event_ready(ev.id,true);
  IF response#>>'{data,countdownEndsAt}' IS NULL THEN
    RAISE EXCEPTION 'Host could not start countdown: %',response;
  END IF;
  response := app.set_event_ready(ev.id,false);
  IF response->>'status' IS DISTINCT FROM 'success' OR
     (SELECT countdown_ends_at FROM app.event WHERE id=ev.id) IS NOT NULL THEN
    RAISE EXCEPTION 'Host could not stop countdown: %',response;
  END IF;
  PERFORM app.set_event_ready(ev.id,true);
  UPDATE app.event SET countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=ev.id;
  response := app.start_event(ev.id);
  IF response#>>'{data,aiSeatCount}' IS DISTINCT FROM '2'
    OR response#>>'{data,state}' IS DISTINCT FROM 'preparing'
    OR response#>>'{data,hasAi}' IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'Wrong launch metadata: %',response;
  END IF;
  RAISE NOTICE 'Verified spectator host readiness, stop and two-seat launch metadata';
END
$spectator$;
ROLLBACK;
