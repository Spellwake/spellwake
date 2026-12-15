-- Ready is personal. Only the transition to a countdown depends on other seats.
BEGIN;

-- Callers hold the event row lock. Repeated clicks preserve the original deadline.
CREATE FUNCTION app.refresh_player_countdown(ev app.event) RETURNS timestamptz
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  seats integer;
  all_ready boolean;
  entry_kind text;
  deadline timestamptz;
BEGIN
  IF ev.origin <> 'player' OR ev.state <> 'lobby' THEN RETURN NULL; END IF;
  SELECT count(*), bool_and(is_ready AND (ev.card_source <> 'constructed' OR deck_revision_id IS NOT NULL))
    FILTER (WHERE controller_kind = 'human')
    INTO seats, all_ready FROM app.event_participant WHERE event_id = ev.id AND NOT dropped;
  SELECT entry_unit INTO entry_kind FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;
  IF seats >= greatest(2, ev.min_seats) AND coalesce(all_ready, ev.host_is_spectator)
     AND seats % (CASE entry_kind WHEN 'team_2' THEN 2 WHEN 'team_3' THEN 3 ELSE 1 END) = 0 THEN
    IF app.lobby_readiness_issue(ev,ev.host_account_id,true) IS NULL THEN
      deadline := coalesce(ev.countdown_ends_at,clock_timestamp() + interval '5 seconds');
    END IF;
  END IF;
  IF deadline IS DISTINCT FROM ev.countdown_ends_at THEN
    UPDATE app.event SET countdown_ends_at = deadline WHERE id = ev.id;
    IF deadline IS NOT NULL THEN
      INSERT INTO app.event_chat_message(event_id,sender_account_id,kind,body)
      VALUES (ev.id,NULL,'system','All players ready · Starting in 5 seconds');
    END IF;
  END IF;
  RETURN deadline;
END $$;
REVOKE ALL ON FUNCTION app.refresh_player_countdown(app.event) FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.set_event_ready(p_event_id uuid, p_ready boolean)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  problem text;
  deadline timestamptz;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' OR ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','event lobby unavailable'));
  END IF;
  SELECT * INTO part FROM app.event_participant
    WHERE event_id = ev.id AND account_id = actor AND controller_kind = 'human' AND NOT dropped FOR UPDATE;
  IF NOT FOUND OR p_ready IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('participant','not seated in this lobby'));
  END IF;
  IF p_ready AND ev.card_source = 'constructed' THEN
    IF part.deck_revision_id IS NULL THEN
      problem := 'Select a legal deck first.';
    ELSIF app.lobby_deck_checks_apply(ev) THEN
      problem := app.lobby_deck_issue(ev,part.deck_revision_id);
    END IF;
    IF problem IS NOT NULL THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck',problem));
    END IF;
  END IF;
  UPDATE app.event_participant SET is_ready = p_ready WHERE id = part.id AND is_ready IS DISTINCT FROM p_ready;
  deadline := app.refresh_player_countdown(ev);
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'eventId',ev.id,'isReady',p_ready,'countdownEndsAt',deadline));
END $$;

-- Keep the existing RPC for older clients. No host can bypass readiness, reset
-- a running clock, or stop on another player's behalf.
CREATE OR REPLACE FUNCTION app.trigger_event_countdown(p_event_id uuid,p_cancel boolean DEFAULT false)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  deadline timestamptz;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.origin <> 'player' OR ev.state <> 'lobby' OR ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','event lobby unavailable'));
  END IF;
  IF p_cancel THEN
    IF ev.countdown_ends_at IS NULL THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','No countdown in progress.'));
    END IF;
    RETURN app.set_event_ready(ev.id,false);
  END IF;
  IF ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('host','only the host can start the countdown'));
  END IF;
  deadline := app.refresh_player_countdown(ev);
  IF deadline IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('ready','Waiting for players to be ready.'));
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('eventId',ev.id,'countdownEndsAt',deadline));
END $$;

-- A host may already be ready when the last bot joins, or when a blocking
-- player leaves. Re-evaluate only after successful roster edits, under lock.
DO $migration$
DECLARE
  source text;
  marker text;
  rpc regprocedure;
BEGIN
  FOREACH rpc IN ARRAY ARRAY[
    'app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure,
    'app.set_event_ai_bot_tier(uuid,uuid,text)'::regprocedure,
    'app.set_event_lent_decks(uuid,uuid,uuid[])'::regprocedure,
    'app.leave_event_lobby(uuid)'::regprocedure,
    'app.kick_event_participant(uuid,uuid)'::regprocedure
  ] LOOP
    source := pg_get_functiondef(rpc);
    marker := substring(source FROM 'RETURN jsonb_build_object\(\s*''status'',\s*''success''');
    IF marker IS NULL OR cardinality(string_to_array(source,marker)) <> 2 THEN
      RAISE EXCEPTION 'Unexpected success path in %', rpc;
    END IF;
    EXECUTE replace(source,marker,$refresh$
  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  PERFORM app.refresh_player_countdown(ev);
  $refresh$ || marker);
  END LOOP;

  -- Check the authoritative clock before spending reservations. Keep the
  -- existing running-event retry and quota checks ahead of this gate.
  source := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker := 'PERFORM app.consume_event_supply_reservations(p_event_id);';
  IF cardinality(string_to_array(source,marker)) <> 2 THEN RAISE EXCEPTION 'Unexpected start path'; END IF;
  EXECUTE replace(source,marker,$gate$
  IF ev.origin = 'player' AND (ev.countdown_ends_at IS NULL OR ev.countdown_ends_at > clock_timestamp()
    OR EXISTS (SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped
      AND controller_kind = 'human' AND NOT is_ready)) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('ready','Wait for the ready countdown.'));
  END IF;
  $gate$ || marker);
END $migration$;
COMMIT;
