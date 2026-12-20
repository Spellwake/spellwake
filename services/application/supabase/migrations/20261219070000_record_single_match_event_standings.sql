BEGIN;

-- Record final match/game standings on app.event_participant when a free
-- player-hosted single_match event concludes so the Event Hub shows the real
-- W-L record (e.g. 1-0 / 0-1) instead of 0-0.
CREATE OR REPLACE FUNCTION app.record_single_match_event_standings(
  p_event uuid,
  p_match uuid
) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_outcome text;
  v_winners uuid[];
BEGIN
  SELECT mr.outcome, COALESCE(mr.winner_seat_ids, ARRAY[]::uuid[])
  INTO v_outcome, v_winners
  FROM app.match_result mr
  WHERE mr.match_id = p_match;

  IF NOT FOUND THEN
    RETURN;
  END IF;

  WITH seat_games AS (
    SELECT
      ms.id AS seat_id,
      ms.account_id,
      ms.seat_index,
      COUNT(gr.id) FILTER (
        WHERE gr.outcome = 'win' AND ms.id = ANY(COALESCE(gr.winner_seat_ids, ARRAY[]::uuid[]))
      )::smallint AS g_wins,
      COUNT(gr.id) FILTER (
        WHERE gr.outcome = 'win' AND NOT (ms.id = ANY(COALESCE(gr.winner_seat_ids, ARRAY[]::uuid[])))
      )::smallint AS g_losses
    FROM app.match_seat ms
    LEFT JOIN app.game g
      ON g.match_id = ms.match_id
     AND g.state = 'completed'
    LEFT JOIN app.game_result gr
      ON gr.game_id = g.id
    WHERE ms.match_id = p_match
    GROUP BY ms.id, ms.account_id, ms.seat_index
  ),
  matched AS (
    SELECT
      ep.id AS participant_id,
      ep.seat_index,
      CASE
        WHEN v_outcome = 'win' AND sg.seat_id = ANY(v_winners) THEN 3
        WHEN v_outcome = 'draw' THEN 1
        ELSE 0
      END AS m_points,
      CASE
        WHEN v_outcome IN ('win', 'draw') THEN 1::smallint
        ELSE 0::smallint
      END AS m_played,
      CASE
        WHEN v_outcome = 'win' AND sg.seat_id = ANY(v_winners) THEN GREATEST(sg.g_wins, 1::smallint)
        ELSE sg.g_wins
      END AS g_wins,
      CASE
        WHEN v_outcome = 'win' AND NOT (sg.seat_id = ANY(v_winners)) THEN GREATEST(sg.g_losses, 1::smallint)
        ELSE sg.g_losses
      END AS g_losses
    FROM app.event_participant ep
    JOIN seat_games sg
      ON (ep.account_id IS NOT NULL AND ep.account_id = sg.account_id)
      OR (ep.account_id IS NULL AND sg.account_id IS NULL AND ep.seat_index = sg.seat_index)
    WHERE ep.event_id = p_event
  ),
  ranked AS (
    SELECT
      participant_id,
      m_points,
      m_played,
      g_wins,
      g_losses,
      CASE
        WHEN m_played > 0 THEN
          ROW_NUMBER() OVER (
            ORDER BY m_points DESC, g_wins DESC, g_losses ASC, seat_index ASC
          )::smallint
        ELSE NULL
      END AS computed_rank
    FROM matched
  )
  UPDATE app.event_participant ep
  SET
    matches_played = r.m_played,
    match_points = r.m_points,
    game_wins = r.g_wins,
    game_losses = r.g_losses,
    final_rank = COALESCE(ep.final_rank, r.computed_rank)
  FROM ranked r
  WHERE ep.id = r.participant_id
    AND ep.matches_played = 0;
END $$;

REVOKE ALL ON FUNCTION app.record_single_match_event_standings(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role;

CREATE OR REPLACE FUNCTION app.finish_free_player_match(p_match uuid)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  finished uuid;
  result jsonb;
BEGIN
  SELECT e.id INTO finished
  FROM app.match m
  JOIN app.match_result mr ON mr.match_id = m.id
  JOIN app.event e ON e.id = m.event_id
  JOIN app.room r ON r.id = m.room_id AND r.launch_event_id = e.id
  WHERE m.id = p_match AND m.state IN ('completed','no_contest') AND NOT m.competitive
    AND e.state = 'running' AND e.origin = 'player' AND NOT e.is_ranked
    AND e.tournament_structure = 'single_match'
    AND e.card_source IN ('constructed', 'sealed_deck', 'booster_draft', 'cube_draft', 'cube_sealed', 'prerelease_sealed')
    AND e.pack_funding_mode = 'none' AND e.host_funding_hold_id IS NULL
    AND e.entry_product_unit_coins = 0 AND e.prize_fee_per_player_coins = 0
    AND e.host_extra_fee_coins = 0 AND e.system_entry_coins = 0
    AND NOT EXISTS (SELECT FROM app.event_prize_slot WHERE event_id = e.id)
    AND NOT EXISTS (SELECT FROM app.event_supply_reservation WHERE event_ref = e.id)
    AND NOT EXISTS (SELECT FROM app.event_participant WHERE event_id = e.id
                    AND (entry_hold_id IS NOT NULL OR payout_operation_id IS NOT NULL))
    AND NOT EXISTS (SELECT FROM app.ante_commitment WHERE match_id = m.id)
    AND NOT EXISTS (SELECT FROM app.match other WHERE other.event_id = e.id AND other.id <> m.id)
  FOR UPDATE OF e;
  IF NOT FOUND THEN RETURN; END IF;

  PERFORM app.record_single_match_event_standings(finished, p_match);

  result := app.complete_event_payouts(finished, NULL);
  IF result->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Failed to close free single-match event %', finished;
  END IF;
END $$;

REVOKE ALL ON FUNCTION app.finish_free_player_match(uuid)
  FROM PUBLIC, anon, authenticated, service_role;

-- Backfill standings for already-completed single_match events that closed
-- before standings recording was added.
SELECT app.record_single_match_event_standings(e.id, m.id)
FROM app.event e
JOIN app.match m ON m.event_id = e.id
JOIN app.match_result mr ON mr.match_id = m.id
WHERE e.state = 'completed'
  AND e.tournament_structure = 'single_match'
  AND m.state = 'completed'
  AND EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = e.id AND ep.matches_played = 0
  )
  AND NOT EXISTS (
    SELECT 1 FROM app.match other
    WHERE other.event_id = e.id AND other.id <> m.id
  )
ORDER BY e.id;

COMMIT;
