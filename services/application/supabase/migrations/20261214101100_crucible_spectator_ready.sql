-- Filling seat two used to lock the deck menu and trigger immediate auto-start.
-- For a spectator running two Crucible bots, let the host finish both loans first.
BEGIN;

CREATE FUNCTION app.crucible_spectator_duel(ev app.event)
RETURNS boolean LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT ev.origin = 'player' AND ev.state = 'lobby' AND ev.host_is_spectator
    AND ev.play_mode = 'open' AND ev.card_source = 'constructed' AND NOT ev.is_ranked
    AND ev.tournament_structure = 'single_match' AND ev.target_seats = 2
    AND EXISTS (SELECT FROM app.format f WHERE f.id = ev.format_id AND f.key = 'crucible')
    AND (SELECT count(*) = 2 AND bool_and(controller_kind = 'ai')
           FROM app.event_participant WHERE event_id = ev.id AND NOT dropped)
$$;
REVOKE ALL ON FUNCTION app.crucible_spectator_duel(app.event) FROM PUBLIC, anon, authenticated;

-- Keep one implementation of seat, entry, deck and countdown checks. All existing
-- callers retain the original signature and cannot initiate a spectator countdown.
DO $countdown$
DECLARE
  src text := pg_get_functiondef('app.refresh_player_countdown(app.event)'::regprocedure);
  signature text := 'app.refresh_player_countdown(ev app.event)';
  gate text := 'AND coalesce(all_ready, ev.host_is_spectator)';
BEGIN
  IF strpos(src, signature) = 0 OR strpos(src, gate) = 0 THEN
    RAISE EXCEPTION 'Unexpected player countdown definition';
  END IF;
  src := replace(src, signature, 'app.refresh_player_countdown(ev app.event, spectator_ready boolean)');
  EXECUTE replace(src, gate, gate || '
     AND (spectator_ready OR ev.countdown_ends_at IS NOT NULL OR NOT app.crucible_spectator_duel(ev))');
END
$countdown$;
REVOKE ALL ON FUNCTION app.refresh_player_countdown(app.event, boolean) FROM PUBLIC, anon, authenticated;

CREATE OR REPLACE FUNCTION app.refresh_player_countdown(ev app.event)
RETURNS timestamptz LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$
  SELECT app.refresh_player_countdown(ev, false)
$$;

DO $ready$
DECLARE
  src text := pg_get_functiondef('app.set_event_ready(uuid,boolean)'::regprocedure);
  marker text := 'SELECT * INTO part FROM app.event_participant';
BEGIN
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'Unexpected ready function'; END IF;
  EXECUTE replace(src, marker, $branch$
  IF actor = ev.host_account_id AND p_ready IS NOT NULL AND app.crucible_spectator_duel(ev) THEN
    IF p_ready THEN
      deadline := app.refresh_player_countdown(ev, true);
      IF deadline IS NULL THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object(
          'ready',coalesce(app.lobby_readiness_issue(ev,actor,true),'Bots are not ready.')));
      END IF;
    ELSE
      UPDATE app.event SET countdown_ends_at = NULL
      WHERE id = ev.id AND countdown_ends_at IS NOT NULL;
    END IF;
    RETURN jsonb_build_object('status','success','data',jsonb_build_object(
      'eventId',ev.id,'isReady',p_ready,'countdownEndsAt',deadline));
  END IF;
  $branch$ || marker);
END
$ready$;
COMMIT;
