BEGIN;

-- Resolve AI lobbyParticipantId through event_pairing / event_pod_seat for
-- tournament matches where match_seat.seat_index is local (0/1) rather than
-- the event's pod seat_index. Keeps bot names consistent between Event Hub
-- pairings and in-match HUD across Swiss / Elimination / Pod rounds.
DO $migration$
DECLARE
  source text := replace(pg_get_functiondef('app.read_match_seats(uuid,uuid,integer)'::regprocedure), chr(13), '');
  old_expr text := replace($old$        'lobbyParticipantId', CASE WHEN s.controller_kind = 'ai' THEN (
          SELECT p.id FROM app.event_participant p
          WHERE p.event_id = m.event_id AND p.seat_index = s.seat_index
            AND p.controller_kind = 'ai' AND NOT p.dropped
        ) END,$old$, chr(13), '');
  new_expr text := $new$        'lobbyParticipantId', CASE WHEN s.controller_kind = 'ai' AND m.event_id IS NOT NULL THEN COALESCE(
          (
            SELECT p.id
            FROM app.event_pairing ep
            JOIN app.event_participant p
              ON p.id = CASE s.seat_index
                WHEN 0 THEN ep.participant_a_id
                WHEN 1 THEN ep.participant_b_id
              END
            WHERE ep.id = m.event_pairing_id
              AND p.controller_kind = 'ai'
              AND NOT p.dropped
          ),
          (
            SELECT p.id
            FROM app.event_pod_seat ps
            JOIN app.event_participant p ON p.id = ps.participant_id
            WHERE m.event_pairing_id IS NULL
              AND ps.match_id = m.id
              AND ps.seat_position = s.seat_index
              AND p.controller_kind = 'ai'
              AND NOT p.dropped
            LIMIT 1
          ),
          (
            SELECT p.id
            FROM app.event_participant p
            WHERE m.event_pairing_id IS NULL
              AND NOT EXISTS (SELECT 1 FROM app.event_pod_seat ps WHERE ps.match_id = m.id)
              AND p.event_id = m.event_id
              AND p.seat_index = s.seat_index
              AND p.controller_kind = 'ai'
              AND NOT p.dropped
            LIMIT 1
          )
        ) END,$new$;
BEGIN
  IF position('FROM app.event_pairing ep' IN source) > 0 THEN
    RETURN;
  END IF;
  IF position(old_expr IN source) = 0 THEN
    RAISE EXCEPTION 'Unknown lobbyParticipantId expression in app.read_match_seats';
  END IF;
  EXECUTE replace(source, old_expr, new_expr);
END $migration$;

COMMIT;
