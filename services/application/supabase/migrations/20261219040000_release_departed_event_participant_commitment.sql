-- Release prior active_commitment on app.event_participant when a human player
-- who has already conceded or been eliminated from a running single-match (bo1)
-- 3+ player game creates or joins a new event lobby, so the partial unique index
-- event_participant_one_active_event_uniq does not reject the new seat.

CREATE OR REPLACE FUNCTION app.guard_event_participant_expired_lobby()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = '' AS $$
BEGIN
  IF NEW.account_id IS NOT NULL AND NEW.active_commitment AND NOT NEW.dropped THEN
    PERFORM app.sweep_actor_expired_lobbies(NEW.account_id);

    UPDATE app.event_participant ep
    SET active_commitment = false
    FROM app.event e
    WHERE ep.event_id = e.id
      AND ep.account_id = NEW.account_id
      AND ep.active_commitment
      AND NOT ep.dropped
      AND e.state = 'running'
      AND e.tournament_structure = 'single_match'
      AND EXISTS (
        SELECT 1
        FROM app.match m
        JOIN app.match_seat ms ON ms.match_id = m.id
        WHERE m.event_id = e.id
          AND m.state IN ('admitting', 'ready', 'active', 'between_games')
          AND ms.account_id = NEW.account_id
          AND ms.controller_kind = 'human'
          AND app.seat_departed_active_game(m.id, ms.id)
      );
  END IF;
  RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION app.guard_event_participant_expired_lobby()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.guard_event_participant_expired_lobby() TO postgres;
