-- Commander Pods (multiplayer_pods) Deterministic Scoring, Reseeding & Finalization
--
-- Canonical Commander Pods rules (no mid-event elimination; players play all rounds
-- across rotating 4-player and 3-player pods):
--   * Pod win:  +5 match_points (+1 game_wins) for the winner; 0 pts (+1 game_losses) for others.
--   * Pod draw: +1 match_points for every active player in the pod.
--   * Finalization: ranks active participants by (match_points DESC, game_wins DESC,
--     game_losses ASC, id ASC) and delegates atomically to app.complete_event_payouts().

BEGIN;

-- Grant authenticated SELECT on public event metadata columns, table_profile_revision,
-- and participant readiness queried by GET /v1/events/{id} (keeps invite_code and financial
-- hold/operation IDs private).
GRANT SELECT (conspiracy_enabled, pack_mix, pack_mix_label, countdown_ends_at)
  ON app.event TO authenticated;
GRANT SELECT ON app.table_profile_revision TO authenticated;
GRANT SELECT (is_ready) ON app.event_participant TO authenticated;

CREATE OR REPLACE FUNCTION app.record_commander_pod_result(
  p_event_id uuid,
  p_pod_index integer,
  p_winner_participant_id uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_pod_size integer;
  v_winner_valid boolean := false;
BEGIN
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
  FOR UPDATE;

  IF NOT FOUND THEN
    RAISE EXCEPTION 'event_not_found' USING ERRCODE = 'P0002';
  END IF;

  IF ev.tournament_structure <> 'multiplayer_pods' THEN
    RAISE EXCEPTION 'not_commander_pods_event' USING ERRCODE = '22023';
  END IF;

  IF ev.state <> 'running' THEN
    RAISE EXCEPTION 'event_not_running' USING ERRCODE = '22023';
  END IF;

  SELECT count(*)::integer INTO v_pod_size
  FROM app.event_participant
  WHERE event_id = p_event_id
    AND pod_index = p_pod_index
    AND NOT dropped;

  IF v_pod_size = 0 THEN
    RAISE EXCEPTION 'pod_not_found' USING ERRCODE = 'P0002';
  END IF;

  IF p_winner_participant_id IS NOT NULL THEN
    SELECT EXISTS (
      SELECT 1
      FROM app.event_participant
      WHERE id = p_winner_participant_id
        AND event_id = p_event_id
        AND pod_index = p_pod_index
        AND NOT dropped
    ) INTO v_winner_valid;

    IF NOT v_winner_valid THEN
      RAISE EXCEPTION 'winner_not_in_pod' USING ERRCODE = '22023';
    END IF;

    -- Pod win: +5 pts to winner, 0 pts to everyone else in the pod.
    UPDATE app.event_participant
    SET match_points = match_points + CASE WHEN id = p_winner_participant_id THEN 5 ELSE 0 END,
        matches_played = matches_played + 1,
        game_wins = game_wins + CASE WHEN id = p_winner_participant_id THEN 1 ELSE 0 END,
        game_losses = game_losses + CASE WHEN id = p_winner_participant_id THEN 0 ELSE 1 END
    WHERE event_id = p_event_id
      AND pod_index = p_pod_index
      AND NOT dropped;

    RETURN jsonb_build_object(
      'status', 'recorded',
      'podIndex', p_pod_index,
      'podSize', v_pod_size,
      'outcome', 'win',
      'winnerParticipantId', p_winner_participant_id,
      'pointsAwarded', 5
    );
  ELSE
    -- Pod draw: +1 pt to every active player in the pod.
    UPDATE app.event_participant
    SET match_points = match_points + 1,
        matches_played = matches_played + 1
    WHERE event_id = p_event_id
      AND pod_index = p_pod_index
      AND NOT dropped;

    RETURN jsonb_build_object(
      'status', 'recorded',
      'podIndex', p_pod_index,
      'podSize', v_pod_size,
      'outcome', 'draw',
      'winnerParticipantId', NULL,
      'pointsAwarded', 1
    );
  END IF;
END;
$$;

REVOKE ALL ON FUNCTION app.record_commander_pod_result(uuid, integer, uuid)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.record_commander_pod_result(uuid, integer, uuid)
  TO service_role;

-- ---------------------------------------------------------------------------
-- Reseed active players into balanced 4-player / 3-player pods for next round
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.reseed_commander_pods_round(
  p_event_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_active_ids uuid[];
  v_count integer;
  v_rem integer;
  v_fours integer;
  v_threes integer;
  v_pod_sizes integer[] := ARRAY[]::integer[];
  v_sz integer;
  v_cursor integer := 1;
  v_pod_idx integer := 0;
  v_next_round smallint;
  i integer;
BEGIN
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
  FOR UPDATE;

  IF NOT FOUND THEN
    RAISE EXCEPTION 'event_not_found' USING ERRCODE = 'P0002';
  END IF;

  IF ev.tournament_structure <> 'multiplayer_pods' THEN
    RAISE EXCEPTION 'not_commander_pods_event' USING ERRCODE = '22023';
  END IF;

  IF ev.state <> 'running' THEN
    RAISE EXCEPTION 'event_not_running' USING ERRCODE = '22023';
  END IF;

  IF ev.current_round >= ev.total_rounds THEN
    RETURN jsonb_build_object(
      'status', 'final_round_reached',
      'currentRound', ev.current_round,
      'totalRounds', ev.total_rounds
    );
  END IF;

  SELECT coalesce(array_agg(id ORDER BY match_points DESC, game_wins DESC, game_losses ASC, id ASC), ARRAY[]::uuid[])
  INTO v_active_ids
  FROM app.event_participant
  WHERE event_id = p_event_id
    AND NOT dropped;

  v_count := cardinality(v_active_ids);
  IF v_count = 0 THEN
    RAISE EXCEPTION 'no_active_participants' USING ERRCODE = '22023';
  END IF;

  IF v_count <= 5 THEN
    v_pod_sizes := ARRAY[v_count];
  ELSE
    v_rem := mod(v_count, 4);
    IF v_rem = 0 THEN
      v_fours := v_count / 4;
      v_threes := 0;
    ELSIF v_rem = 3 THEN
      v_fours := (v_count - 3) / 4;
      v_threes := 1;
    ELSIF v_rem = 2 THEN
      v_fours := (v_count - 6) / 4;
      v_threes := 2;
    ELSE
      v_fours := (v_count - 9) / 4;
      v_threes := 3;
    END IF;

    FOR i IN 1..v_fours LOOP
      v_pod_sizes := array_append(v_pod_sizes, 4);
    END LOOP;
    FOR i IN 1..v_threes LOOP
      v_pod_sizes := array_append(v_pod_sizes, 3);
    END LOOP;
  END IF;

  FOREACH v_sz IN ARRAY v_pod_sizes LOOP
    FOR i IN 1..v_sz LOOP
      UPDATE app.event_participant
      SET pod_index = v_pod_idx
      WHERE id = v_active_ids[v_cursor];
      v_cursor := v_cursor + 1;
    END LOOP;
    v_pod_idx := v_pod_idx + 1;
  END LOOP;

  v_next_round := ev.current_round + 1;
  UPDATE app.event
  SET current_round = v_next_round
  WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'reseeded',
    'currentRound', v_next_round,
    'podCount', cardinality(v_pod_sizes),
    'podSizes', to_jsonb(v_pod_sizes)
  );
END;
$$;

REVOKE ALL ON FUNCTION app.reseed_commander_pods_round(uuid)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.reseed_commander_pods_round(uuid)
  TO service_role;

-- ---------------------------------------------------------------------------
-- Finalize Commander Pods event: compute deterministic ranks and pay out
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.finalize_commander_pods_event(
  p_event_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_rankings jsonb;
BEGIN
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
  FOR UPDATE;

  IF NOT FOUND THEN
    RAISE EXCEPTION 'event_not_found' USING ERRCODE = 'P0002';
  END IF;

  IF ev.tournament_structure <> 'multiplayer_pods' THEN
    RAISE EXCEPTION 'not_commander_pods_event' USING ERRCODE = '22023';
  END IF;

  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object('participantId', ranked.id, 'finalRank', ranked.final_rank)
      ORDER BY ranked.final_rank ASC
    ),
    '[]'::jsonb
  )
  INTO v_rankings
  FROM (
    SELECT
      id,
      row_number() OVER (
        ORDER BY dropped ASC, match_points DESC, game_wins DESC, game_losses ASC, id ASC
      )::smallint AS final_rank
    FROM app.event_participant
    WHERE event_id = p_event_id
  ) ranked;

  RETURN app.complete_event_payouts(p_event_id, v_rankings);
END;
$$;

REVOKE ALL ON FUNCTION app.finalize_commander_pods_event(uuid)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.finalize_commander_pods_event(uuid)
  TO service_role;

COMMIT;
