-- Prevent concurrent tournament lifecycle sweeps from colliding on `app.event`
-- `FOR UPDATE` row locks and hitting `statement_timeout` under load.

CREATE OR REPLACE FUNCTION app.sweep_tournament_lifecycle()
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_match_id uuid;
  v_ev_id uuid;
  v_recorded integer := 0;
  v_advanced integer := 0;
  v_completed integer := 0;
  v_res jsonb;
BEGIN
  -- 1. Reconcile any finished tournament matches not yet reflected in pairings / pods.
  FOR v_match_id IN
    SELECT DISTINCT m.id
    FROM app.match m
    JOIN app.match_result mr ON mr.match_id = m.id
    JOIN app.event e ON e.id = m.event_id
    WHERE e.state = 'running'
      AND e.tournament_structure <> 'single_match'
      AND (
        EXISTS (
          SELECT 1 FROM app.event_pairing ep
          WHERE ep.event_id = e.id AND ep.match_id = m.id AND ep.state <> 'completed'
        )
        OR EXISTS (
          SELECT 1 FROM app.event_pod_seat ps
          WHERE ps.event_id = e.id AND ps.match_id = m.id AND ps.state <> 'completed'
        )
      )
    ORDER BY m.id ASC
    LIMIT 64
  LOOP
    IF pg_try_advisory_xact_lock(hashtext('sweep_match_result:' || v_match_id::text)) THEN
      v_res := app.record_event_match_result(v_match_id);
      IF v_res->>'status' = 'recorded' THEN
        v_recorded := v_recorded + 1;
      END IF;
    END IF;
  END LOOP;

  -- 2. Ensure every running multi-round event has current-round pairings and advances if ready.
  -- Skip any event currently locked by a concurrent sweep or lobby action instead of blocking.
  FOR v_ev_id IN
    SELECT e.id
    FROM app.event e
    WHERE e.state = 'running'
      AND e.tournament_structure <> 'single_match'
    ORDER BY e.started_at ASC NULLS LAST, e.id ASC
    LIMIT 64
    FOR UPDATE SKIP LOCKED
  LOOP
    IF pg_try_advisory_xact_lock(hashtext('sweep_tournament:' || v_ev_id::text)) THEN
      PERFORM app.generate_event_round_pairings(v_ev_id);
      v_res := app.advance_or_finalize_event(v_ev_id);
      IF v_res->>'status' = 'advanced' THEN
        v_advanced := v_advanced + 1;
      ELSIF v_res->>'status' = 'completed' THEN
        v_completed := v_completed + 1;
      END IF;
    END IF;
  END LOOP;

  RETURN jsonb_build_object(
    'recorded', v_recorded,
    'advanced', v_advanced,
    'completed', v_completed
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_tournament_lifecycle()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sweep_tournament_lifecycle() TO service_role;
