-- Disable anti-rope turn clocks for solo Custom Card Playtest rooms
-- (`app.room.is_custom_playtest = true`) so card authors can inspect cards and
-- test interactions against Basic Bot without being auto-passed or auto-conceded.
BEGIN;

CREATE OR REPLACE FUNCTION app.init_match_turn_clocks(p_match uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  m app.match;
  inserted_count integer := 0;
BEGIN
  SELECT * INTO STRICT m FROM app.match WHERE id = p_match FOR SHARE;
  IF m.room_id IS NOT NULL AND EXISTS (
    SELECT 1 FROM app.room r WHERE r.id = m.room_id AND r.is_custom_playtest
  ) THEN
    RETURN 0;
  END IF;
  IF m.structure = 'bo1' THEN
    INSERT INTO app.match_seat_turn_clock(
      match_seat_id, policy_ref, priority_window_ms, time_bank_ms, max_time_bank_ms,
      turn_regen_ms, reconnect_grace_ms, single_decision_cap_ms, timeout_strikes, max_strikes
    )
    SELECT s.id, 'bo1-anti-rope-v1', 25000, 60000, 120000, 15000, 90000, NULL, 0, 2
    FROM app.match_seat s WHERE s.match_id = m.id
    ON CONFLICT (match_seat_id) DO NOTHING;
  ELSE
    INSERT INTO app.match_seat_turn_clock(
      match_seat_id, policy_ref, priority_window_ms, time_bank_ms, max_time_bank_ms,
      turn_regen_ms, reconnect_grace_ms, single_decision_cap_ms, timeout_strikes, max_strikes
    )
    SELECT s.id, 'bo3-overall-bank-v2', 180000, 1800000, 1800000, 0, 90000, 180000, 0, 2
    FROM app.match_seat s WHERE s.match_id = m.id
    ON CONFLICT (match_seat_id) DO NOTHING;
  END IF;
  GET DIAGNOSTICS inserted_count = ROW_COUNT;
  RETURN inserted_count;
END $$;

REVOKE ALL ON FUNCTION app.init_match_turn_clocks(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.init_match_turn_clocks(uuid) TO service_role;

CREATE OR REPLACE FUNCTION app.read_idle_active_games(
  p_active_releases uuid[],
  p_owner text,
  p_idle_seconds integer DEFAULT 15,
  p_limit integer DEFAULT 32
) RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_now timestamptz := clock_timestamp();
BEGIN
  IF p_active_releases IS NULL
     OR cardinality(p_active_releases) = 0
     OR p_owner IS NULL
     OR btrim(p_owner) = ''
     OR p_idle_seconds IS NULL
     OR p_idle_seconds NOT BETWEEN 1 AND 3600
     OR p_limit IS NULL
     OR p_limit NOT BETWEEN 1 AND 64 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid idle active games request';
  END IF;

  RETURN jsonb_build_object(
    'items',
    coalesce((
      SELECT jsonb_agg(item_row.payload ORDER BY item_row.last_event_at ASC, item_row.game_id ASC)
      FROM (
        SELECT
          cand.game_id,
          cand.last_event_at,
          jsonb_build_object(
            'gameId', cand.game_id,
            'matchId', cand.match_id,
            'structure', cand.structure,
            'clocks', cand.clocks
          ) AS payload
        FROM (
          SELECT
            g.id AS game_id,
            m.id AS match_id,
            m.structure,
            ev.last_event_at,
            (
              SELECT coalesce(jsonb_agg(
                jsonb_build_object(
                  'seatId', sc.seat_id,
                  'policyRef', sc.policy_ref,
                  'timeBankMs', sc.time_bank_ms,
                  'timeoutStrikes', sc.timeout_strikes,
                  'maxStrikes', sc.max_strikes,
                  'status', sc.status,
                  'clockRevision', sc.clock_revision::text,
                  'actedSinceClockTick', sc.acted_since_clock_tick,
                  'decisionIdleMs', sc.decision_idle_ms
                )
                ORDER BY sc.seat_index
              ), '[]'::jsonb)
              FROM (
                SELECT
                  s.id AS seat_id,
                  s.seat_index,
                  clk.policy_ref,
                  clk.time_bank_ms,
                  clk.timeout_strikes,
                  clk.max_strikes,
                  clk.status,
                  clk.clock_revision,
                  EXISTS (
                    SELECT 1
                    FROM app.game_event ge
                    JOIN app.command_receipt child
                      ON child.id = ge.source_receipt_id
                     AND child.scope = 'host_candidate_v1'
                    JOIN app.command_receipt parent
                      ON parent.id = CASE
                           WHEN child.request_ref ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                           THEN child.request_ref::uuid
                         END
                     AND parent.principal_key = 'native-seat:' || s.id::text
                     AND parent.scope = 'native_player_v1'
                     AND parent.state = 'accepted'
                    WHERE ge.game_id = g.id
                      AND ge.context_id = cp.context_id
                      AND ge.accepted_at > clk.updated_at
                  ) AS acted_since_clock_tick,
                  greatest(
                    0::bigint,
                    floor(extract(epoch FROM (v_now - greatest(ev.last_event_at, clk.updated_at))) * 1000)::bigint
                  ) AS decision_idle_ms
                FROM app.match_seat s
                JOIN app.match_seat_turn_clock clk ON clk.match_seat_id = s.id
                WHERE s.match_id = m.id
                  AND s.controller_kind = 'human'
              ) sc
            ) AS clocks,
            EXISTS (
              SELECT 1
              FROM app.match_seat s
              JOIN app.match_seat_turn_clock clk ON clk.match_seat_id = s.id
              CROSS JOIN LATERAL (
                SELECT
                  EXISTS (
                    SELECT 1
                    FROM app.game_event ge
                    JOIN app.command_receipt child
                      ON child.id = ge.source_receipt_id
                     AND child.scope = 'host_candidate_v1'
                    JOIN app.command_receipt parent
                      ON parent.id = CASE
                           WHEN child.request_ref ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                           THEN child.request_ref::uuid
                         END
                     AND parent.principal_key = 'native-seat:' || s.id::text
                     AND parent.scope = 'native_player_v1'
                     AND parent.state = 'accepted'
                    WHERE ge.game_id = g.id
                      AND ge.context_id = cp.context_id
                      AND ge.accepted_at > clk.updated_at
                  ) AS acted,
                  greatest(
                    0::bigint,
                    floor(extract(epoch FROM (v_now - greatest(ev.last_event_at, clk.updated_at))) * 1000)::bigint
                  ) AS idle_ms
              ) stats
              WHERE s.match_id = m.id
                AND s.controller_kind = 'human'
                AND clk.status = 'active'
                AND stats.idle_ms >= (p_idle_seconds::bigint * 1000)
                AND (
                  (
                    clk.policy_ref = 'bo1-anti-rope-v1'
                    AND stats.idle_ms >= CASE
                      WHEN stats.acted OR clk.timeout_strikes = 0 THEN 25000
                      WHEN clk.timeout_strikes = 1 THEN 15000
                      ELSE 8000
                    END
                  )
                  OR (
                    clk.policy_ref = 'bo3-overall-bank-v2'
                    AND stats.idle_ms >= least(180000::bigint, clk.time_bank_ms::bigint)
                  )
                )
            ) AS has_due_seat
          FROM app.match m
          JOIN app.game g
            ON g.id = m.current_game_id
           AND g.match_id = m.id
           AND g.state = 'active'
          JOIN app.operational_state op
            ON op.game_id = g.id
           AND op.owner_instance_ref = p_owner
           AND op.availability = 'available'
          JOIN app.game_checkpoint cp
            ON cp.game_id = g.id
           AND cp.accepted_revision = g.accepted_revision
          JOIN app.game_context ctx
            ON ctx.id = cp.context_id
           AND ctx.game_id = g.id
           AND ctx.release_id = ANY(p_active_releases)
          CROSS JOIN LATERAL (
            SELECT coalesce(
              (
                SELECT max(e.accepted_at)
                FROM app.game_event e
                WHERE e.game_id = g.id
                  AND e.context_id = cp.context_id
              ),
              m.started_at
            ) AS last_event_at
          ) ev
          WHERE m.state = 'active'
            AND m.availability = 'available'
            AND NOT EXISTS (
              SELECT 1
              FROM app.room r
              WHERE r.id = m.room_id
                AND r.is_custom_playtest
            )
            AND ev.last_event_at <= v_now - make_interval(secs => p_idle_seconds)
        ) cand
        WHERE cand.has_due_seat
        ORDER BY cand.last_event_at ASC, cand.game_id ASC
        LIMIT p_limit
      ) item_row
    ), '[]'::jsonb)
  );
END $$;

REVOKE ALL ON FUNCTION app.read_idle_active_games(uuid[], text, integer, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_idle_active_games(uuid[], text, integer, integer)
  TO service_role;

DELETE FROM app.match_seat_turn_clock clk
USING app.match_seat s, app.match m, app.room r
WHERE clk.match_seat_id = s.id
  AND m.id = s.match_id
  AND r.id = m.room_id
  AND r.is_custom_playtest;

COMMIT;
