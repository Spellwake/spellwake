BEGIN;

-- Keep automatic target-seat countdowns and explicit spectator readiness
-- on the same path. Filling the last bot seat is not a host ready vote.
DO $countdown$
DECLARE
  src text := pg_get_functiondef('app.refresh_player_countdown(app.event,boolean)'::regprocedure);
BEGIN
  IF strpos(src,'greatest(2, ev.min_seats)')=0 OR strpos(src,'app.crucible_spectator_duel(ev)')=0 THEN
    RAISE EXCEPTION 'unknown countdown contract';
  END IF;
  EXECUTE replace(src,'greatest(2, ev.min_seats)','greatest(2, ev.target_seats)');
END $countdown$;
CREATE OR REPLACE FUNCTION app.refresh_player_countdown(ev app.event) RETURNS timestamptz
LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$
  SELECT app.refresh_player_countdown(ev, false)
$$;

-- A failed start may withdraw the caller's vote only on the countdown it saw.
CREATE FUNCTION app.release_failed_event_ready(p_event_id uuid, p_deadline timestamptz)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM 1 FROM app.event
  WHERE id = p_event_id AND state = 'lobby' AND host_account_id = app.current_account_id()
    AND countdown_ends_at = p_deadline AND p_deadline <= clock_timestamp()
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN '{"status":"fail","data":{"event":"Countdown changed."}}'::jsonb;
  END IF;
  RETURN app.set_event_ready(p_event_id, false);
END $$;
REVOKE ALL ON FUNCTION app.release_failed_event_ready(uuid,timestamptz) FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION app.release_failed_event_ready(uuid,timestamptz) TO authenticated;

-- Shared by embedded and standalone workers. A discovery pass renews the
-- lease at most once per five seconds regardless of worker count.
CREATE TABLE app.event_worker_lease (
  singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
  seen_at timestamptz NOT NULL
);
ALTER TABLE app.event_worker_lease ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_worker_lease FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_worker_lease FROM PUBLIC, anon, authenticated, service_role;

CREATE FUNCTION app.report_event_worker() RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NOT EXISTS (SELECT FROM app.event_worker_lease WHERE seen_at > clock_timestamp() - interval '5 seconds') THEN
    INSERT INTO app.event_worker_lease(seen_at) VALUES (clock_timestamp())
    ON CONFLICT (singleton) DO UPDATE SET seen_at = excluded.seen_at
    WHERE app.event_worker_lease.seen_at < excluded.seen_at - interval '5 seconds';
  END IF;
  RETURN true;
END $$;
REVOKE ALL ON FUNCTION app.report_event_worker() FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION app.report_event_worker() TO service_role;

CREATE FUNCTION app.event_bots_online() RETURNS boolean
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (SELECT FROM app.event_worker_lease WHERE seen_at > clock_timestamp() - interval '45 seconds')
$$;
REVOKE ALL ON FUNCTION app.event_bots_online() FROM PUBLIC, anon, authenticated, service_role;

-- Recheck under the existing event lock, before taking holds or committing.
DO $guard$
DECLARE
  src text;
  marker text;
  unavailable text := $sql$
    RETURN '{"status":"fail","data":{"event":"Bots are temporarily unavailable."}}'::jsonb;
  $sql$;
BEGIN
  src := pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure);
  marker := '''participants'', v_map';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown participant response'; END IF;
  EXECUTE replace(src,marker,'''botsOnline'', app.event_bots_online(), ' || marker);

  src := pg_get_functiondef('app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure);
  marker := 'IF NOT ev.allow_ai_bots THEN';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown bot seat admission'; END IF;
  EXECUTE replace(src,marker,'IF NOT app.event_bots_online() THEN ' || unavailable || ' END IF; ' || marker);

  src := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker := 'IF seat_count < ev.min_seats THEN';
  IF strpos(src,marker) = 0 THEN RAISE EXCEPTION 'unknown event admission'; END IF;
  EXECUTE replace(src,marker,$sql$
    IF ev.origin = 'player' AND NOT app.event_bots_online() AND EXISTS (
      SELECT FROM app.event_participant WHERE event_id=ev.id AND NOT dropped AND controller_kind='ai'
    ) THEN $sql$ || unavailable || ' END IF; ' || marker);

  src := pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure);
  marker := 'INSERT INTO app.match(';
  IF strpos(src,marker) = 0 OR strpos(src,'launch app.event') = 0 THEN
    RAISE EXCEPTION 'unknown reservation contract';
  END IF;
  EXECUTE replace(src,marker,$sql$
    IF launch.state='lobby' AND NOT app.event_bots_online() AND EXISTS (
      SELECT FROM app.event_participant WHERE event_id=launch.id AND NOT dropped AND controller_kind='ai'
    ) THEN
      failure := jsonb_build_object('event','Bots are temporarily unavailable.');
      RAISE EXCEPTION USING ERRCODE='SW001', MESSAGE='event worker offline';
    END IF;
  $sql$ || marker);
END $guard$;

-- A receipt and its write commit together. No client can read the receipt
-- table. Bind each ID to the exact operation and arguments of one account.
CREATE TABLE app.event_write_receipt (
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  request_id uuid NOT NULL,
  fingerprint bytea NOT NULL,
  response jsonb NOT NULL,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (account_id,request_id)
);
ALTER TABLE app.event_write_receipt ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_write_receipt FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_write_receipt FROM PUBLIC, anon, authenticated, service_role;
CREATE INDEX event_write_expiry ON app.event_write_receipt(created_at);

CREATE FUNCTION app.execute_event_write(p_request uuid, p_action text, p_args jsonb)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  prior app.event_write_receipt;
  signature bytea := sha256(convert_to(jsonb_build_array(p_action,p_args)::text,'UTF8'));
  ev uuid := (p_args->>'p_event_id')::uuid;
  params jsonb := p_args->'p_params';
  result jsonb;
  variant jsonb;
BEGIN
  IF actor IS NULL OR p_request IS NULL THEN
    RETURN '{"status":"fail","data":{"account":"unavailable"}}'::jsonb;
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended(actor::text || p_request::text, 0));
  SELECT * INTO prior FROM app.event_write_receipt WHERE account_id=actor AND request_id=p_request;
  IF FOUND THEN
    IF prior.fingerprint <> signature THEN
      RETURN '{"status":"fail","data":{"request":"different action"}}'::jsonb;
    END IF;
    RETURN prior.response;
  END IF;
  CASE p_action
    WHEN 'create_event_lobby' THEN
      BEGIN
        result := app.create_event_lobby(params);
        IF result->>'status' = 'success' AND (
          (params->>'conspiracyEnabled')::boolean OR jsonb_array_length(params->'packMix') > 0
          OR nullif(btrim(params->>'packMixLabel'),'') IS NOT NULL
        ) THEN
          variant := app.set_event_variant_options((result#>>'{data,eventId}')::uuid,
            coalesce((params->>'conspiracyEnabled')::boolean,false),
            coalesce(params->'packMix','[]'::jsonb),params->>'packMixLabel');
          IF variant->>'status' IS DISTINCT FROM 'success' THEN
            RAISE EXCEPTION USING ERRCODE='SW002', MESSAGE='event options rejected';
          END IF;
        END IF;
      EXCEPTION WHEN SQLSTATE 'SW002' THEN RETURN variant;
      END;
    WHEN 'join_event_lobby' THEN
      result := app.join_event_lobby(ev,p_args->>'p_team_ref',(p_args->>'p_deck_revision_id')::uuid,
        (p_args->>'p_owned_packs_to_use')::smallint,(p_args->>'p_pool_id')::uuid,
        p_args->>'p_invite_code',nullif(p_args->'p_owned_pack_mix','null'::jsonb));
    WHEN 'send_event_chat_message' THEN
      result := app.send_event_chat_message(ev,p_args->>'p_body');
    WHEN 'submit_tournament_deck' THEN
      result := app.submit_tournament_deck(ev,(p_args->>'p_round')::integer,(p_args->>'p_expected')::uuid,
        ARRAY(SELECT jsonb_array_elements_text(p_args->'p_main')::uuid),p_args->'p_basics',p_args->'p_side_basics');
    WHEN 'submit_phantom_action' THEN
      result := app.submit_phantom_action(ev,ARRAY(SELECT jsonb_array_elements_text(p_args->'p_item_ids')::uuid),
        nullif(p_args->'p_basics','null'::jsonb),(p_args->>'p_burn_item_id')::uuid);
    ELSE RETURN '{"status":"fail","data":{"request":"invalid action"}}'::jsonb;
  END CASE;
  IF result->>'status' = 'success' THEN
    INSERT INTO app.event_write_receipt(account_id,request_id,fingerprint,response)
      VALUES(actor,p_request,signature,result);
  END IF;
  RETURN result;
END $$;
REVOKE ALL ON FUNCTION app.execute_event_write(uuid,text,jsonb) FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION app.execute_event_write(uuid,text,jsonb) TO authenticated;

-- The same supervisor that opens reserved games also covers a host that
-- disappeared after reserving the game but before finalizing the opening.
CREATE FUNCTION app.reconcile_event_openings(p_limit integer) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  item record;
  result jsonb;
  reservation app.match;
  incident jsonb;
  reason text;
BEGIN
  DELETE FROM app.event_write_receipt WHERE (account_id,request_id) IN (
    SELECT account_id,request_id FROM app.event_write_receipt
    WHERE created_at < statement_timestamp() - interval '1 day' ORDER BY created_at LIMIT 100
  );
  FOR item IN
    SELECT e.id event_id, m.id match_id, g.id game_id
    FROM app.game g JOIN app.match m ON m.reserved_game_id=g.id AND m.id=g.match_id
    JOIN app.event e ON e.id=m.event_id
    WHERE g.state='reserved' AND g.game_index=0 AND m.state='ready' AND m.availability='available'
      AND e.state='running' AND e.origin='player' AND e.tournament_structure='single_match'
      AND e.started_at < statement_timestamp() - interval '5 seconds'
      AND NOT EXISTS (SELECT FROM app.match_spectator_policy WHERE match_id=m.id)
    ORDER BY e.started_at, m.id LIMIT p_limit FOR UPDATE OF e SKIP LOCKED
  LOOP
    BEGIN
      result := app.finalize_event_single_match(item.event_id,item.match_id,item.game_id);
      IF result->>'status' IS DISTINCT FROM 'success' THEN
        RAISE WARNING 'event opening reconciliation refused for %',item.match_id;
      END IF;
    EXCEPTION WHEN OTHERS THEN
      RAISE WARNING 'event opening reconciliation failed for % (%)',item.match_id,SQLSTATE;
    END;
  END LOOP;

  -- If the host disconnected during provisioning, stop an expired bot
  -- countdown under the same lock as admission. The existing event trigger
  -- retires its preparation and bindings. Human-only tables are unaffected.
  IF app.event_bots_online() THEN RETURN; END IF;
  FOR item IN
    SELECT e.id, e.host_account_id FROM app.event e
    WHERE e.origin='player' AND e.state='lobby' AND e.tournament_structure='single_match'
      AND e.countdown_ends_at < statement_timestamp() - interval '90 seconds'
      AND EXISTS (SELECT FROM app.event_participant WHERE event_id=e.id AND NOT dropped AND controller_kind='ai')
    ORDER BY e.countdown_ends_at, e.id LIMIT p_limit FOR UPDATE OF e SKIP LOCKED
  LOOP
    UPDATE app.event_participant SET is_ready=false WHERE event_id=item.id
      AND account_id=item.host_account_id AND controller_kind='human' AND NOT dropped AND is_ready;
    UPDATE app.event SET countdown_ends_at=NULL WHERE id=item.id;
  END LOOP;

  IF EXISTS (SELECT FROM app.event_worker_lease
             WHERE seen_at > clock_timestamp() - interval '5 minutes') THEN RETURN; END IF;
  -- Use the existing no-contest settlement path for a stranded initial
  -- reservation. Never cancel a started game or a human's opening choice.
  FOR item IN
    SELECT m.id, m.room_id, g.id game_id FROM app.event e
    JOIN app.match m ON m.event_id=e.id
    JOIN app.game g ON g.match_id=m.id AND g.id=m.reserved_game_id
    WHERE e.origin='player' AND e.state='running' AND e.tournament_structure='single_match'
      AND e.started_at < statement_timestamp() - interval '5 minutes'
      AND g.game_index=0 AND g.state='reserved' AND m.state='ready' AND m.availability='available'
      AND EXISTS (SELECT FROM app.match_seat WHERE match_id=m.id AND controller_kind='ai')
      AND NOT EXISTS (SELECT FROM app.opening_wait WHERE game_id=g.id AND released_at IS NULL)
      AND NOT EXISTS (SELECT FROM app.native_opening_selection WHERE game_id=g.id AND first_id IS NULL
        AND (choice_paused_at IS NOT NULL OR choice_expires_at > statement_timestamp()))
    ORDER BY e.started_at,m.id LIMIT p_limit FOR UPDATE OF e SKIP LOCKED
  LOOP
    BEGIN
      PERFORM id FROM app.account WHERE id IN (
        SELECT account_id FROM app.match_seat WHERE match_id=item.id
        UNION SELECT sponsor_id FROM app.match_seat WHERE match_id=item.id
      ) ORDER BY id FOR NO KEY UPDATE;
      PERFORM id FROM app.room WHERE id=item.room_id FOR NO KEY UPDATE;
      PERFORM b.id FROM app.ai_runner_binding b JOIN app.room_slot slot ON slot.id=b.room_slot_id
        WHERE slot.room_id=item.room_id OR b.match_seat_id IN (SELECT id FROM app.match_seat WHERE match_id=item.id)
        ORDER BY b.id FOR NO KEY UPDATE OF b;
      SELECT * INTO reservation FROM app.match WHERE id=item.id AND state='ready'
        AND availability='available' AND reserved_game_id=item.game_id FOR NO KEY UPDATE;
      IF NOT FOUND OR app.event_bots_online() OR EXISTS (
        SELECT FROM app.native_opening_selection WHERE game_id=item.game_id AND first_id IS NULL
          AND (choice_paused_at IS NOT NULL OR choice_expires_at > clock_timestamp())
      ) THEN CONTINUE; END IF;
      reason := 'event-worker-timeout:' || item.game_id::text;
      PERFORM app.restore_ai_usage_reservation(item.id);
      incident := app.pause_match_between_games(item.id,reservation.revision,reservation.availability_revision,
        clock_timestamp(),'server_process',reason,item.game_id);
      IF incident->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'reservation changed';
      END IF;
      result := app.finalize_unrecoverable_match(item.id,reservation.revision+1,reservation.availability_revision+1,
        (incident#>>'{data,incidentId}')::uuid,reason);
      IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'settlement refused'; END IF;
    EXCEPTION WHEN OTHERS THEN
      RAISE WARNING 'reservation settlement failed for % (%)',item.id,SQLSTATE;
    END;
  END LOOP;
END $$;
REVOKE ALL ON FUNCTION app.reconcile_event_openings(integer) FROM PUBLIC, anon, authenticated, service_role;
DO $sweep$
DECLARE
  src text := pg_get_functiondef('app.read_pending_native_openings(integer)'::regprocedure);
  marker text := 'PERFORM app.sweep_table_loads(v_lim);';
BEGIN
  IF strpos(src,marker)=0 THEN RAISE EXCEPTION 'unknown native opening sweep'; END IF;
  EXECUTE replace(src,marker,'PERFORM app.reconcile_event_openings(v_lim); ' || marker);
END $sweep$;
COMMIT;
