-- The host has already counted down at the event level. Bot bootstrap can
-- start a second timer on the internal room before provisioning returns.
BEGIN;
DO $launch$
DECLARE
  backing text := pg_get_functiondef('app.provision_event_backing_room(uuid,uuid,uuid,uuid)'::regprocedure);
  reserve text := pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure);
  timer text := $marker$WHERE id = lobby.id RETURNING * INTO lobby;
  END IF;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'phase', 'ready'$marker$;
  chat text := 'PERFORM app.ensure_game_conversation(reserved_match);';
BEGIN
  IF strpos(backing,timer) = 0 OR strpos(reserve,chat) = 0 THEN
    RAISE EXCEPTION 'Unexpected single match launch definition';
  END IF;
  EXECUTE replace(backing, timer, $branch$WHERE id = lobby.id RETURNING * INTO lobby;
  ELSIF lobby.state = 'countdown' AND lobby.countdown_at > clock_timestamp()
      AND app.crucible_spectator_duel(ev) AND ev.countdown_ends_at <= clock_timestamp() THEN
    UPDATE app.room SET countdown_at = clock_timestamp(), revision = revision + 1
    $branch$ || timer);

  -- Game chat is private to seated humans. Spectators do not join it.
  EXECUTE replace(reserve, chat, $branch$IF EXISTS (
        SELECT FROM app.match_seat WHERE match_id = reserved_match AND controller_kind = 'human'
      ) THEN
        PERFORM app.ensure_game_conversation(reserved_match);
      END IF;$branch$);
END
$launch$;
COMMIT;
