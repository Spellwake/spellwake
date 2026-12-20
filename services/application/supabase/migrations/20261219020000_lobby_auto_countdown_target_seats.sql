-- Player lobbies with min_seats < target_seats (e.g. 8-seat Draft or Swiss with
-- min_seats = 4) must only auto-fire the 5-second ready countdown once target_seats
-- are filled; hosts can still start early at >= min_seats via manual start.
BEGIN;

CREATE OR REPLACE FUNCTION app.refresh_player_countdown(ev app.event) RETURNS timestamptz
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
  IF seats >= greatest(2, ev.target_seats) AND coalesce(all_ready, ev.host_is_spectator)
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

COMMIT;
