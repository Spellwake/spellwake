-- Project active anti-rope turn clocks onto app.read_match_seats, account for
-- human action micro-rope bank drain + BO1 per-turn bank regeneration, and sweep
-- BO3 between-game sideboard deadlines in NativeLifecycleSupervisor.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Project active seat turn clocks on app.read_match_seats
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_match_seats(
  p_match uuid,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  m app.match;
  v_current_context_id uuid;
  v_last_event_at timestamptz;
  items jsonb;
  cursor_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF p_match IS NULL OR p_match = '00000000-0000-0000-0000-000000000000'::uuid OR NOT app.can_read_match(p_match) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;

  SELECT * INTO m FROM app.match WHERE id = p_match;

  IF m.state = 'active' AND m.current_game_id IS NOT NULL THEN
    SELECT cp.context_id
    INTO v_current_context_id
    FROM app.game g
    JOIN app.game_checkpoint cp
      ON cp.game_id = g.id
     AND cp.accepted_revision = g.accepted_revision
    WHERE g.id = m.current_game_id
      AND g.state = 'active';

    IF v_current_context_id IS NOT NULL THEN
      SELECT max(e.accepted_at)
      INTO v_last_event_at
      FROM app.game_event e
      WHERE e.game_id = m.current_game_id
        AND e.context_id = v_current_context_id;
    END IF;
  END IF;

  SELECT COALESCE(jsonb_agg(body ORDER BY id), '[]'::jsonb)
  INTO items
  FROM (
    SELECT
      s.id,
      jsonb_build_object(
        'id', s.id,
        'seatIndex', s.seat_index::text,
        'controllerKind', s.controller_kind,
        'aiTier', CASE WHEN s.controller_kind = 'ai' THEN s.ai_tier END,
        'lobbyParticipantId', CASE WHEN s.controller_kind = 'ai' AND m.event_id IS NOT NULL THEN COALESCE(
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
        ) END,
        'person', CASE WHEN s.controller_kind = 'human' THEN jsonb_build_object(
          'id', a.id,
          'username', CASE WHEN a.state = 'deleted' THEN 'Deleted player' ELSE a.username END,
          'isDeleted', a.state = 'deleted'
        ) END,
        'clock', CASE WHEN c.id IS NOT NULL THEN jsonb_build_object(
          'remainingMs', c.remaining_ms::text,
          'revision', c.clock_revision::text,
          'policyRef', c.policy_ref,
          'paused', c.paused,
          'lastAccountedAt', c.last_accounted_at
        ) END,
        'turnClock', CASE
          WHEN m.state = 'active'
           AND s.controller_kind = 'human'
           AND tc.match_seat_id IS NOT NULL
           AND tc.status = 'active' THEN
            jsonb_build_object(
              'policyRef', tc.policy_ref,
              'priorityWindowMs', tc.priority_window_ms,
              'timeBankMs', tc.time_bank_ms,
              'maxTimeBankMs', tc.max_time_bank_ms,
              'timeoutStrikes', tc.timeout_strikes,
              'maxStrikes', tc.max_strikes,
              'status', tc.status,
              'windowStartedAt', greatest(coalesce(v_last_event_at, m.started_at), tc.updated_at),
              'actedSinceClockTick', EXISTS (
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
                WHERE v_current_context_id IS NOT NULL
                  AND ge.game_id = m.current_game_id
                  AND ge.context_id = v_current_context_id
                  AND ge.accepted_at > tc.updated_at
              )
            )
          ELSE NULL
        END,
        'cardArtProfile', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' AND prof.id IS NOT NULL THEN app.profile_art_snapshot(prof) ELSE NULL END,
        'selectedBadge', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN prof.selected_badge ELSE NULL END,
        'supporter', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.active_supporter_tier_slug(a.id) IS NOT NULL ELSE false END,
        'supporterTier', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.active_supporter_tier_slug(a.id) ELSE NULL END,
        'highestRank', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.highest_account_rank_json(a.id) ELSE NULL END,
        'formatRank', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.format_account_rank_json(a.id, m.format_id) ELSE NULL END
      ) AS body
    FROM app.match_seat s
    LEFT JOIN app.account a ON a.id = s.account_id
    LEFT JOIN app.profile prof ON prof.account_id = a.id
    LEFT JOIN app.match_clock c ON c.match_seat_id = s.id
    LEFT JOIN app.match_seat_turn_clock tc ON tc.match_seat_id = s.id
    WHERE s.match_id = p_match
      AND (p_after IS NULL OR s.id > p_after)
    ORDER BY s.id
    LIMIT p_limit
  ) page;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'id')::uuid;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'matchId', p_match,
      'items', items,
      'nextCursor', cursor_id
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_match_seats(uuid, uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_match_seats(uuid, uuid, integer)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 2. Human action micro-rope bank drain + BO1 per-turn bank regeneration
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.account_turn_clock_action(
  p_game uuid,
  p_acting_seat uuid,
  p_turn_started_seat uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_started_at timestamptz;
  v_context_id uuid;
  v_latest_at timestamptz;
  v_prev_at timestamptz;
  v_clk app.match_seat_turn_clock;
  v_elapsed_ms integer;
  v_free_window_ms integer;
  v_debit_ms integer;
  v_next_bank_ms integer;
  v_bank_drained boolean := false;
  v_turn_regenerated boolean := false;
BEGIN
  IF p_game IS NULL OR p_acting_seat IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid turn clock action inputs';
  END IF;

  SELECT m.started_at, cp.context_id
  INTO v_started_at, v_context_id
  FROM app.game g
  JOIN app.match m ON m.id = g.match_id
  JOIN app.game_checkpoint cp
    ON cp.game_id = g.id
   AND cp.accepted_revision = g.accepted_revision
  WHERE g.id = p_game
    AND g.state = 'active'
    AND m.state = 'active';

  IF NOT FOUND THEN
    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object('bankDrained', false, 'turnRegenerated', false)
    );
  END IF;

  SELECT max(e.accepted_at)
  INTO v_latest_at
  FROM app.game_event e
  WHERE e.game_id = p_game
    AND e.context_id = v_context_id;

  SELECT e.accepted_at
  INTO v_prev_at
  FROM app.game_event e
  WHERE e.game_id = p_game
    AND e.context_id = v_context_id
  ORDER BY e.event_sequence DESC
  OFFSET 1
  LIMIT 1;

  v_latest_at := coalesce(v_latest_at, clock_timestamp());
  v_prev_at := coalesce(v_prev_at, v_started_at, v_latest_at);

  -- Account for acting seat's elapsed thinking time (micro-rope bank drain + strike reset).
  SELECT *
  INTO v_clk
  FROM app.match_seat_turn_clock
  WHERE match_seat_id = p_acting_seat
    AND status = 'active'
  FOR UPDATE;

  IF FOUND THEN
    v_elapsed_ms := greatest(
      0,
      least(
        3600000,
        floor(extract(epoch FROM (v_latest_at - greatest(v_prev_at, v_clk.updated_at))) * 1000)::integer
      )
    );

    IF v_clk.policy_ref = 'bo1-anti-rope-v1' THEN
      v_free_window_ms := CASE
        WHEN v_clk.timeout_strikes = 0 THEN v_clk.priority_window_ms
        WHEN v_clk.timeout_strikes = 1 THEN 15000
        ELSE 8000
      END;
      v_debit_ms := greatest(0, v_elapsed_ms - v_free_window_ms);
      v_next_bank_ms := greatest(0, v_clk.time_bank_ms - v_debit_ms);

      IF v_debit_ms > 0 OR v_clk.timeout_strikes > 0 THEN
        UPDATE app.match_seat_turn_clock
        SET time_bank_ms = v_next_bank_ms,
            timeout_strikes = 0,
            clock_revision = clock_revision + 1,
            updated_at = greatest(updated_at, v_latest_at)
        WHERE match_seat_id = p_acting_seat;
        v_bank_drained := v_debit_ms > 0;
      END IF;
    ELSIF v_clk.policy_ref = 'bo3-overall-bank-v2' AND v_elapsed_ms > 0 THEN
      v_next_bank_ms := greatest(0, v_clk.time_bank_ms - v_elapsed_ms);
      UPDATE app.match_seat_turn_clock
      SET time_bank_ms = v_next_bank_ms,
          clock_revision = clock_revision + 1,
          updated_at = greatest(updated_at, v_latest_at)
      WHERE match_seat_id = p_acting_seat;
      v_bank_drained := v_next_bank_ms < v_clk.time_bank_ms;
    END IF;
  END IF;

  -- Regenerate +15s/turn (capped at max_time_bank_ms) for a seat starting a new BO1 turn.
  IF p_turn_started_seat IS NOT NULL THEN
    UPDATE app.match_seat_turn_clock
    SET time_bank_ms = least(max_time_bank_ms, time_bank_ms + turn_regen_ms),
        clock_revision = clock_revision + 1
    WHERE match_seat_id = p_turn_started_seat
      AND policy_ref = 'bo1-anti-rope-v1'
      AND status = 'active'
      AND turn_regen_ms > 0
      AND time_bank_ms < max_time_bank_ms;
    v_turn_regenerated := FOUND;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'bankDrained', v_bank_drained,
      'turnRegenerated', v_turn_regenerated
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.account_turn_clock_action(uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.account_turn_clock_action(uuid, uuid, uuid)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 3. BO3 between-games sideboard deadline scheduling and expiry sweep
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.sweep_between_game_deadlines(
  p_seconds integer DEFAULT 180,
  p_limit integer DEFAULT 32
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_rec record;
  v_observed jsonb;
  v_source_hash text;
  v_reply text;
  v_qualification text;
  v_response jsonb;
  v_due timestamptz;
  v_scheduled integer := 0;
  v_expired integer := 0;
BEGIN
  IF p_seconds IS NULL OR p_seconds NOT BETWEEN 15 AND 86400
     OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 64 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid between-game deadline sweep parameters';
  END IF;

  FOR v_rec IN
    SELECT
      d.id AS decision_id,
      d.match_id,
      d.deadline_revision,
      d.clock_revision,
      d.deadline_policy_ref,
      d.deadline_at,
      d.deadline_source_receipt_id,
      m.revision AS match_revision,
      m.availability_revision,
      m.profile_id,
      f.key AS format_key,
      coalesce(previous.selected_deck_revision_id, seat.source_revision_id) AS expected_deck
    FROM app.between_game_decision d
    JOIN app.match m
      ON m.id = d.match_id
     AND m.state = 'between_games'
     AND m.availability = 'available'
    JOIN app.match_seat seat
      ON seat.id = d.seat_id
     AND seat.match_id = m.id
    JOIN app.game g
      ON g.id = d.after_game_id
    JOIN app.format f
      ON f.id = m.format_id
    LEFT JOIN app.game prev
      ON prev.match_id = g.match_id
     AND prev.game_index = g.game_index - 1
    LEFT JOIN app.between_game_decision previous
      ON previous.after_game_id = prev.id
     AND previous.seat_id = seat.id
     AND previous.state = 'answered'
    WHERE d.state = 'pending'
      AND (
        d.deadline_policy_ref IS NULL
        OR (
          d.deadline_policy_ref = 'native-between-keep-deck-v1'
          AND d.deadline_at <= clock_timestamp()
        )
      )
    ORDER BY coalesce(d.deadline_at, m.started_at) ASC, d.id ASC
    LIMIT p_limit
  LOOP
    BEGIN
      IF v_rec.expected_deck IS NULL THEN
        CONTINUE;
      END IF;
      v_observed := app.read_native_between_source(
        v_rec.decision_id,
        v_rec.match_revision,
        v_rec.expected_deck
      );
      IF v_observed->>'status' IS DISTINCT FROM 'success' THEN
        CONTINUE;
      END IF;
      v_source_hash := v_observed->'data'->>'sourceHash';
      IF v_source_hash IS NULL OR btrim(v_source_hash) = '' THEN
        CONTINUE;
      END IF;

      v_reply := 'native-between-reply-v1/' || v_source_hash;
      v_qualification := 'native-constructed-between-v1/' || v_rec.format_key || '/' || v_source_hash;

      IF v_rec.deadline_policy_ref IS NULL THEN
        v_due := clock_timestamp() + make_interval(secs => p_seconds);
        v_response := app.schedule_between_game_deadline(
          v_rec.decision_id,
          v_rec.match_revision,
          v_rec.deadline_revision,
          v_rec.clock_revision,
          v_rec.availability_revision,
          v_rec.profile_id,
          'native-between-keep-deck-v1',
          v_due,
          v_qualification,
          v_rec.decision_id
        );
        IF v_response->>'status' = 'success' THEN
          v_scheduled := v_scheduled + 1;
        END IF;
      ELSIF v_rec.deadline_policy_ref = 'native-between-keep-deck-v1'
        AND v_rec.deadline_at <= clock_timestamp() THEN
        v_response := app.expire_between_game_deadline(
          v_rec.decision_id,
          v_rec.deadline_revision,
          v_rec.expected_deck,
          v_reply,
          v_qualification,
          coalesce(v_rec.deadline_source_receipt_id, v_rec.decision_id)
        );
        IF v_response->>'status' = 'success' THEN
          v_expired := v_expired + 1;
        END IF;
      END IF;
    EXCEPTION
      WHEN OTHERS THEN
        CONTINUE;
    END;
  END LOOP;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'scheduled', v_scheduled,
      'expired', v_expired
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_between_game_deadlines(integer, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sweep_between_game_deadlines(integer, integer)
  TO service_role;

NOTIFY pgrst, 'reload schema';
COMMIT;
