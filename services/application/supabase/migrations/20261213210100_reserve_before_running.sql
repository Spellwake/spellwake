-- Player-created constructed games have two stages. The authenticated host
-- requests preparation. Only successful server-side reservation commits the
-- start, including supply, entry holds, host fees and activity, in one transaction.
BEGIN;

-- Initialization and countdown both use this gate. Without Collection here
-- its auto-seated AI stays unready even when the pool has legal decks.
CREATE OR REPLACE FUNCTION app.lobby_deck_checks_apply(ev app.event)
RETURNS boolean LANGUAGE sql IMMUTABLE SET search_path='' AS $$
  SELECT ev.origin='player' AND ev.state='lobby'
    AND ev.play_mode IN ('open','collection')
    AND ev.card_source='constructed' AND ev.tournament_structure='single_match'
$$;

DO $readiness$
DECLARE
  src text := pg_get_functiondef('app.lobby_bot_ready(app.event,uuid)'::regprocedure);
  old_release text := $old$CASE WHEN commander THEN headers->>'x-commander-release' END$old$;
  old_legality text := $old$CASE WHEN commander THEN headers->>'x-commander-legality' END$old$;
BEGIN
  IF position(old_release IN src)=0 OR position(old_legality IN src)=0 THEN
    RAISE EXCEPTION 'Unknown lobby deck preflight';
  END IF;
  -- As with Commander these are only preflight hints. Reservation uses service pins.
  src := replace(src,old_release,$new$CASE WHEN commander THEN headers->>'x-commander-release'
      WHEN ev.origin='player' AND ev.tournament_structure='single_match' THEN headers->>'x-constructed-release' END$new$);
  EXECUTE replace(src,old_legality,$new$CASE WHEN commander THEN headers->>'x-commander-legality'
      WHEN ev.origin='player' AND ev.tournament_structure='single_match' THEN headers->>'x-constructed-legality' END$new$);
END $readiness$;

-- Extract the existing settlement code so that other event types keep their
-- original path, and neither public callers nor retries can settle separately.
DO $start$
DECLARE
  src text := replace(pg_get_functiondef('app.start_event(uuid)'::regprocedure),chr(13),'');
  boundary text := 'PERFORM app.consume_event_supply_reservations(p_event_id);';
  entry_point text := 'IF actor IS NULL THEN';
  format_info text := $format$'formatKey', (SELECT key FROM app.format WHERE id = ev.format_id)$format$;
  internal text;
BEGIN
  IF position(boundary IN src)=0 OR position(entry_point IN src)=0 OR position(format_info IN src)=0
     OR position('v_resolved_rounds smallint;' IN src)=0 THEN
    RAISE EXCEPTION 'Unknown event start contract';
  END IF;
  internal := $helper$
    CREATE FUNCTION app.commit_event_start(ev app.event, seat_count integer, v_entry_unit text)
    RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $function$
    DECLARE
      p_event_id uuid := ev.id;
      actor uuid := ev.host_account_id;
  $helper$ || substring(src FROM position('non_host_humans integer;' IN src)
    FOR position(entry_point IN src)-position('non_host_humans integer;' IN src))
    || substring(src FROM position(boundary IN src));
  EXECUTE internal;
  REVOKE ALL ON FUNCTION app.commit_event_start(app.event,integer,text)
    FROM PUBLIC,anon,authenticated,service_role;

  src := left(src,position('non_host_humans integer;' IN src)-1) || E'BEGIN\n  '
    || substring(src FROM position(entry_point IN src) FOR position(boundary IN src)-position(entry_point IN src));
  src := src || $new$
  IF ev.origin='player' AND ev.tournament_structure='single_match' AND ev.card_source='constructed' THEN
    RETURN jsonb_build_object('status','success','data',jsonb_build_object(
      'eventId',ev.id,'state','preparing','singleMatch',true,
      'formatKey', (SELECT key FROM app.format WHERE id = ev.format_id)));
  END IF;
  RETURN app.commit_event_start(ev,seat_count,v_entry_unit);
END $function$
$new$;
  EXECUTE replace(src,format_info,format_info || $metadata$,
      'playMode',ev.play_mode,'hasAi',EXISTS (
        SELECT FROM app.event_participant WHERE event_id=ev.id AND NOT dropped AND controller_kind='ai'
      )$metadata$);
END $start$;

-- A stopped countdown invalidates that exact preparation. Never reuse its
-- runner, loans or selected decks after a seat or tier change.
CREATE FUNCTION app.discard_single_match_preparation() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
  prepared uuid;
  runner record;
BEGIN
  SELECT id INTO prepared FROM app.room WHERE launch_event_id=OLD.id
    AND state IN ('lobby','countdown') FOR NO KEY UPDATE;
  IF prepared IS NULL OR EXISTS (SELECT FROM app.match WHERE room_id=prepared) THEN RETURN NEW; END IF;
  FOR runner IN
    SELECT b.id,b.bootstrap_receipt_id FROM app.ai_runner_binding b
    JOIN app.room_slot s ON s.id=b.room_slot_id
    WHERE s.room_id=prepared AND b.desired_state='running' ORDER BY b.id
  LOOP
    PERFORM app.request_ai_stop(runner.id,runner.bootstrap_receipt_id);
  END LOOP;
  UPDATE app.room SET state='closed',countdown_at=NULL,launch_event_id=NULL,revision=revision+1
    WHERE id=prepared;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.discard_single_match_preparation() FROM PUBLIC,anon,authenticated,service_role;
CREATE TRIGGER discard_single_match_preparation AFTER UPDATE OF state,countdown_ends_at ON app.event
  FOR EACH ROW WHEN (OLD.origin='player' AND OLD.tournament_structure='single_match'
    AND OLD.card_source='constructed' AND OLD.state='lobby' AND NEW.state <> 'running'
    AND (NEW.state <> 'lobby' OR OLD.countdown_ends_at IS DISTINCT FROM NEW.countdown_ends_at))
  EXECUTE FUNCTION app.discard_single_match_preparation();

DO $reserve$
DECLARE
  src text := replace(pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure),chr(13),'');
  fence text := 'SELECT array_agg(DISTINCT actor ORDER BY actor) INTO actors';
  reserve text := 'INSERT INTO app.match(';
  accept text := 'accepted_at := clock_timestamp();';
  reset_slots text := 'UPDATE app.room_slot SET ready = false WHERE retired_at IS NULL AND room_id = p_room;';
BEGIN
  IF position(fence IN src)=0 OR position(reserve IN src)=0 OR position(accept IN src)=0
    OR position('receipt app.command_receipt;' IN src)=0 OR position(reset_slots IN src)=0 THEN
    RAISE EXCEPTION 'Unknown match reservation contract';
  END IF;
  src := replace(src,'receipt app.command_receipt;', 'launch app.event; receipt app.command_receipt;');
  -- A rejected reservation does not revoke a current runner's confirmation.
  -- Provision still checks the grant, deck, epoch and configuration on retry.
  src := replace(src,reset_slots,$reset$UPDATE app.room_slot SET ready=false
      WHERE retired_at IS NULL AND room_id=p_room
        AND (launch.id IS NULL OR controller_kind='human');$reset$);
  src := replace(src,fence,$lock$
  -- Serialize with Stop and all roster changes before acquiring room locks.
  SELECT e.* INTO launch FROM app.event e JOIN app.room r ON r.launch_event_id=e.id
    WHERE r.id=p_room AND e.origin='player' AND e.tournament_structure='single_match'
      AND e.card_source='constructed' FOR UPDATE OF e;
  $lock$ || fence);
  src := replace(src,reserve,$check$
      IF launch.id IS NOT NULL AND launch.state <> 'running' AND (
        launch.state <> 'lobby' OR launch.id IS DISTINCT FROM lobby.launch_event_id
        OR launch.countdown_ends_at IS NULL OR launch.countdown_ends_at > clock_timestamp()
        OR launch.lobby_expires_at <= clock_timestamp()
        OR (SELECT count(*) FROM app.event_participant WHERE event_id=launch.id AND NOT dropped)
            NOT BETWEEN launch.min_seats AND launch.target_seats
        OR EXISTS (
          SELECT FROM (SELECT * FROM app.event_participant WHERE event_id=launch.id AND NOT dropped) p
          FULL JOIN (SELECT * FROM app.room_slot WHERE room_id=p_room AND retired_at IS NULL) s
            USING (seat_index)
          WHERE p.id IS NULL OR s.id IS NULL OR NOT p.is_ready OR NOT s.ready
            OR (p.controller_kind,p.account_id,p.sponsor_account_id,p.team_ref)
              IS DISTINCT FROM (s.controller_kind,s.account_id,s.sponsor_id,s.team_ref)
            OR (p.controller_kind='human' AND p.deck_revision_id IS DISTINCT FROM s.deck_revision_id)
            OR (p.controller_kind='ai' AND p.ai_tier IS DISTINCT FROM s.ai_tier)
        )
      ) THEN
        failure := jsonb_build_object('event','Countdown or players changed.');
        RAISE EXCEPTION USING ERRCODE='SW001', MESSAGE='single match no longer ready';
      END IF;
      $check$ || reserve);
  EXECUTE replace(src,accept,$commit$
      IF launch.state='lobby' THEN
        PERFORM app.commit_event_start(launch,
          (SELECT count(*)::integer FROM app.event_participant WHERE event_id=launch.id AND NOT dropped),
          (SELECT entry_unit FROM app.table_profile_revision WHERE id=launch.table_profile_revision_id));
      END IF;
      $commit$ || accept);
END $reserve$;

COMMIT;
