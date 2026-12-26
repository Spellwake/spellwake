-- Wire MTG Arena-style per-seat anti-rope turn clocks (bo1-anti-rope-v1 and
-- bo3-overall-bank-v2) for all active matches, add idle active-game discovery
-- for the NativeLifecycleSupervisor, and add automatic stale/superseded-release
-- match retirement so abandoned or unreplayable matches never linger forever.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Automatic initialization of app.match_seat_turn_clock for active matches
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sync_match_turn_clocks_on_active()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
  IF NEW.state = 'active' AND NEW.accepted_release_id IS NOT NULL THEN
    PERFORM app.init_match_turn_clocks(NEW.id);
  END IF;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.sync_match_turn_clocks_on_active()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

DROP TRIGGER IF EXISTS match_init_turn_clocks_trg ON app.match;
CREATE TRIGGER match_init_turn_clocks_trg
  AFTER INSERT OR UPDATE OF state ON app.match
  FOR EACH ROW
  WHEN (NEW.state = 'active' AND NEW.accepted_release_id IS NOT NULL)
  EXECUTE FUNCTION app.sync_match_turn_clocks_on_active();

CREATE OR REPLACE FUNCTION app.sync_match_seat_turn_clock_on_insert()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
  IF EXISTS (
    SELECT 1
    FROM app.match m
    WHERE m.id = NEW.match_id
      AND m.state = 'active'
      AND m.accepted_release_id IS NOT NULL
  ) THEN
    PERFORM app.init_match_turn_clocks(NEW.match_id);
  END IF;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.sync_match_seat_turn_clock_on_insert()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

DROP TRIGGER IF EXISTS match_seat_init_turn_clock_trg ON app.match_seat;
CREATE TRIGGER match_seat_init_turn_clock_trg
  AFTER INSERT ON app.match_seat
  FOR EACH ROW
  EXECUTE FUNCTION app.sync_match_seat_turn_clock_on_insert();

-- Backfill any currently active admitted matches opened before this trigger existed.
DO $$
DECLARE
  v_match_id uuid;
BEGIN
  FOR v_match_id IN
    SELECT m.id
    FROM app.match m
    WHERE m.state = 'active'
      AND m.accepted_release_id IS NOT NULL
      AND EXISTS (
        SELECT 1
        FROM app.match_seat s
        LEFT JOIN app.match_seat_turn_clock clk ON clk.match_seat_id = s.id
        WHERE s.match_id = m.id
          AND clk.match_seat_id IS NULL
      )
  LOOP
    PERFORM app.init_match_turn_clocks(v_match_id);
  END LOOP;
END $$;

-- ---------------------------------------------------------------------------
-- 2. Idle active game discovery for anti-rope turn clock enforcement
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.read_idle_active_games(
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

-- ---------------------------------------------------------------------------
-- 3. Automatic stale and superseded-release match retirement
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.sweep_stale_active_matches(
  p_active_releases uuid[],
  p_superseded_idle_seconds integer DEFAULT 900,
  p_abandoned_idle_seconds integer DEFAULT 1800,
  p_limit integer DEFAULT 16
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_now timestamptz := clock_timestamp();
  v_rec record;
  v_op app.operational_state;
  v_match app.match;
  v_retired integer := 0;
  v_reason text;
BEGIN
  IF p_active_releases IS NULL
     OR cardinality(p_active_releases) = 0
     OR p_superseded_idle_seconds IS NULL
     OR p_superseded_idle_seconds NOT BETWEEN 60 AND 86400
     OR p_abandoned_idle_seconds IS NULL
     OR p_abandoned_idle_seconds NOT BETWEEN 60 AND 86400
     OR p_limit IS NULL
     OR p_limit NOT BETWEEN 1 AND 64 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid stale match sweep parameters';
  END IF;

  FOR v_rec IN
    SELECT
      m.id AS match_id,
      m.state AS match_state,
      m.current_game_id,
      (m.accepted_release_id IS NULL OR NOT (m.accepted_release_id = ANY(p_active_releases))) AS is_superseded
    FROM app.match m
    LEFT JOIN app.game g ON g.id = m.current_game_id
    CROSS JOIN LATERAL (
      SELECT coalesce(
        (
          SELECT max(e.accepted_at)
          FROM app.game_event e
          WHERE e.game_id = g.id
        ),
        m.started_at
      ) AS last_activity_at
    ) act
    WHERE m.state IN ('ready', 'active', 'between_games')
      AND m.accepted_release_id IS NOT NULL
      AND (
        (
          NOT (m.accepted_release_id = ANY(p_active_releases))
          AND act.last_activity_at <= v_now - make_interval(secs => p_superseded_idle_seconds)
        )
        OR act.last_activity_at <= v_now - make_interval(secs => p_abandoned_idle_seconds)
      )
    ORDER BY act.last_activity_at ASC, m.id ASC
    LIMIT p_limit
    FOR UPDATE OF m SKIP LOCKED
  LOOP
    v_reason := CASE
      WHEN v_rec.is_superseded THEN 'stale_superseded_release_sweep'
      ELSE 'stale_abandoned_match_sweep'
    END;

    BEGIN
      SELECT * INTO v_match FROM app.match WHERE id = v_rec.match_id;
      IF NOT FOUND OR v_match.state NOT IN ('ready', 'active', 'between_games') THEN
        CONTINUE;
      END IF;

      IF v_match.availability = 'available' THEN
        IF v_match.current_game_id IS NOT NULL THEN
          SELECT * INTO v_op
          FROM app.operational_state
          WHERE game_id = v_match.current_game_id;

          IF FOUND AND v_op.availability = 'available' THEN
            PERFORM app.pause_game_incident(
              v_match.current_game_id,
              v_op.owner_instance_ref,
              v_op.fence_epoch,
              v_op.revision,
              clock_timestamp(),
              'server_process',
              v_reason,
              gen_random_uuid()
            );
          END IF;
        ELSIF v_match.state IN ('ready', 'between_games') THEN
          PERFORM app.pause_match_between_games(
            v_match.id,
            v_match.revision,
            v_match.availability_revision,
            clock_timestamp(),
            'server_process',
            v_reason,
            gen_random_uuid()
          );
        END IF;

        SELECT * INTO v_match FROM app.match WHERE id = v_rec.match_id;
      END IF;

      IF v_match.availability = 'recovering' AND v_match.incident_receipt_id IS NOT NULL THEN
        PERFORM app.finalize_unrecoverable_match(
          v_match.id,
          v_match.revision,
          v_match.availability_revision,
          v_match.incident_receipt_id,
          v_reason
        );
        v_retired := v_retired + 1;
      END IF;
    EXCEPTION WHEN OTHERS THEN
      -- Skip any match that concurrently transitioned or failed an operational guard;
      -- the next sweep cycle will reconcile it cleanly.
      NULL;
    END;
  END LOOP;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('retired', v_retired)
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_stale_active_matches(uuid[], integer, integer, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sweep_stale_active_matches(uuid[], integer, integer, integer)
  TO service_role;

COMMIT;
