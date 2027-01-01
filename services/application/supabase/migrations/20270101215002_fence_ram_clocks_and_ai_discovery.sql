BEGIN;

-- A v106 writer has no reservation. The deployment helper marks only the
-- new generation ready after all old machines have retired. No timeout can
-- substitute for this acknowledgement.
CREATE FUNCTION app.native_ram_handoff(p_deployment uuid, p_complete boolean)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
BEGIN
  IF p_deployment IS NULL OR p_deployment = '00000000-0000-0000-0000-000000000000' THEN
    RETURN false;
  END IF;
  IF p_complete THEN
    INSERT INTO app.supervisor_lease(domain, worker_id, expires_at)
    VALUES ('ram-handoff:' || p_deployment::text, p_deployment, 'infinity')
    ON CONFLICT (domain) DO NOTHING;
  END IF;
  RETURN EXISTS (SELECT FROM app.supervisor_lease WHERE domain = 'ram-handoff:' || p_deployment::text);
END
$$;
REVOKE ALL ON FUNCTION app.native_ram_handoff(uuid,boolean) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.native_ram_handoff(uuid,boolean) TO service_role;

-- Serialize cancellation with the original reservation. Remember cancelled
-- tokens even when the HTTP cancellation overtakes the original request.
-- Only a client that has not staged or acknowledged any move may cancel.
CREATE FUNCTION app.cancel_native_ram_reservation(p_game uuid, p_epoch numeric, p_writer uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' OR p_writer IS NULL
     OR p_game IS NULL OR p_epoch IS NULL THEN RETURN false; END IF;
  PERFORM FROM app.game WHERE id = p_game FOR UPDATE;
  INSERT INTO app.supervisor_lease(domain, worker_id, expires_at)
  VALUES ('ram-cancelled:' || p_writer::text, p_writer, 'infinity') ON CONFLICT (domain) DO NOTHING;
  DELETE FROM app.supervisor_lease WHERE domain = 'ram:' || p_game::text || ':' || p_epoch::text
    AND worker_id = p_writer;
  RETURN true;
END
$$;
REVOKE ALL ON FUNCTION app.cancel_native_ram_reservation(uuid,numeric,uuid) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.cancel_native_ram_reservation(uuid,numeric,uuid) TO service_role;

-- A host label may span several replicas. Reserve the current SQL basis before
-- acknowledging the first RAM move, under the same game lock as system commits.
-- This is a durability barrier, not a timed election. A crashed writer requires
-- explicit host-fence recovery, never silent takeover of its dirty checkpoint.
CREATE FUNCTION app.reserve_native_ram_batch(p_game uuid, p_owner text, p_epoch numeric, p_revision numeric, p_writer uuid, p_deployment uuid DEFAULT NULL)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
DECLARE
  key text := 'ram:' || p_game::text || ':' || p_epoch::text;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'RAM reservation requires read committed';
  END IF;
  IF p_writer IS NULL OR p_writer = '00000000-0000-0000-0000-000000000000'
    OR p_epoch::text !~ '^(0|[1-9][0-9]{0,77})$' THEN
    RETURN false;
  END IF;
  IF p_deployment IS NOT NULL AND NOT app.native_ram_handoff(p_deployment, false) THEN
    RETURN false;
  END IF;
  PERFORM FROM app.game WHERE id = p_game AND state = 'active'
    AND accepted_revision = p_revision FOR UPDATE;
  IF NOT FOUND THEN RETURN false; END IF;
  IF EXISTS (SELECT FROM app.supervisor_lease WHERE domain = 'ram-cancelled:' || p_writer::text) THEN
    RETURN false;
  END IF;
  PERFORM FROM app.operational_state WHERE game_id = p_game AND availability = 'available'
    AND owner_instance_ref = p_owner AND fence_epoch = p_epoch FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN false; END IF;

  INSERT INTO app.supervisor_lease(domain, worker_id, expires_at)
  VALUES (key, p_writer, 'infinity') ON CONFLICT (domain) DO NOTHING;
  RETURN FOUND OR EXISTS (
    SELECT FROM app.supervisor_lease WHERE domain = key AND worker_id = p_writer
  );
END
$$;
REVOKE ALL ON FUNCTION app.reserve_native_ram_batch(uuid,text,numeric,numeric,uuid,uuid)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.reserve_native_ram_batch(uuid,text,numeric,numeric,uuid,uuid) TO service_role;

-- Both timeout paths (and the standalone clock worker) commit through the
-- system boundary. Check after locking, preserving idempotent receipt replay.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.commit_native_host_input(uuid,uuid,jsonb,jsonb)'::regprocedure);
  anchor text := 'source:=app.lock_native_game_source(p_game);';
BEGIN
  IF strpos(src, anchor) = 0 THEN RAISE EXCEPTION 'missing system game lock'; END IF;
  EXECUTE replace(src, anchor, anchor || $guard$
 IF EXISTS (SELECT FROM app.supervisor_lease
            WHERE domain = 'ram:' || p_game::text || ':' || (source->'native'->'operational'->>'fenceEpoch')) THEN
   RAISE EXCEPTION USING ERRCODE='PT409',MESSAGE='native RAM checkpoint pending';
 END IF;$guard$);
END
$migration$;

-- The first step's transport envelope identifies the batch across chunks.
-- Never release the marker on a failed, partial or foreign commit. A lost
-- final response may be retried without a marker only as a receipt replay.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.commit_native_ram_batch(uuid,text,numeric,jsonb)'::regprocedure);
  locked text := 'source := app.lock_native_game_source(p_game);';
  done text := '  END;' || chr(10) || chr(10) || '  RETURN jsonb_build_object(';
BEGIN
  src := replace(src, chr(13), '');
  IF strpos(src, locked) = 0 OR strpos(src, done) = 0 THEN RAISE EXCEPTION 'missing RAM batch fence'; END IF;
  src := replace(src, locked, locked || $guard$
    IF EXISTS (SELECT FROM app.supervisor_lease
               WHERE domain = 'ram:' || p_game::text || ':' || p_epoch::text
                 AND worker_id::text IS DISTINCT FROM p_steps->0->>'writerId') THEN
      -- A legacy client treats a fence failure as permission to discard RAM.
      -- Even on a misconfigured rollout it must retain and retry its batch.
      IF p_steps->0->>'writerId' IS NULL THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('batch','handoff pending'));
      END IF;
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('fence','foreign RAM writer'));
    END IF;$guard$);
  EXECUTE replace(src, done, $release$  END;

  IF p_steps->0 ? 'writerId' THEN
    IF committed_count > 0 AND NOT EXISTS (
      SELECT FROM app.supervisor_lease WHERE domain = 'ram:' || p_game::text || ':' || p_epoch::text
        AND worker_id::text = p_steps->0->>'writerId'
    ) THEN
      RAISE EXCEPTION USING ERRCODE='PT409',MESSAGE='missing native RAM reservation';
    END IF;
    IF p_steps->0->'finalChunk' = 'true'::jsonb THEN
      DELETE FROM app.supervisor_lease WHERE domain = 'ram:' || p_game::text || ':' || p_epoch::text
        AND worker_id::text = p_steps->0->>'writerId';
    END IF;
  END IF;

  RETURN jsonb_build_object($release$);
END
$migration$;

-- Skip dirty games before LIMIT so they cannot crowd clean games off the
-- idle page. The commit-time guard above also covers read/write races.
DO $migration$
DECLARE
  target regprocedure;
  src text;
  anchor text := 'op.availability=''available''';
BEGIN
  FOREACH target IN ARRAY ARRAY[
    'app.read_idle_active_games(uuid[],text,integer,integer)'::regprocedure,
    'app.read_commander_clock_page(uuid,text,uuid,integer)'::regprocedure,
    'app.read_private_pilot_clock_page(uuid,text,uuid,integer)'::regprocedure
  ] LOOP
    src := replace(pg_get_functiondef(target), 'op.availability = ''available''', anchor);
    IF strpos(src, anchor) = 0 THEN RAISE EXCEPTION 'missing clock owner filter in %', target; END IF;
    EXECUTE replace(src, anchor, anchor || $guard$
      AND NOT EXISTS (SELECT FROM app.supervisor_lease
                      WHERE domain = 'ram:' || g.id::text || ':' || op.fence_epoch::text)$guard$);
  END LOOP;
END
$migration$;

-- A mandatory decision can drain the clock without advancing the game. It
-- needs the same game lock and RAM barrier as a system transition.
CREATE FUNCTION app.record_native_clock_warning(p_game uuid, p_revision numeric, p_seat uuid,
  p_expected_revision numeric, p_next_time_bank_ms integer, p_next_strikes smallint)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'clock warning requires read committed';
  END IF;
  PERFORM FROM app.game g JOIN app.match_seat s ON s.match_id = g.match_id
    WHERE g.id = p_game AND g.state = 'active' AND g.accepted_revision = p_revision
      AND s.id = p_seat FOR UPDATE OF g;
  IF NOT FOUND OR EXISTS (
    SELECT FROM app.operational_state op JOIN app.supervisor_lease l
      ON l.domain = 'ram:' || p_game::text || ':' || op.fence_epoch::text
    WHERE op.game_id = p_game
  ) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('clock','stale_or_pending'));
  END IF;
  RETURN app.record_turn_clock_tick(p_seat,p_expected_revision,p_next_time_bank_ms,p_next_strikes,0,'active');
END
$$;
REVOKE ALL ON FUNCTION app.record_native_clock_warning(uuid,numeric,uuid,numeric,integer,smallint)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.record_native_clock_warning(uuid,numeric,uuid,numeric,integer,smallint) TO service_role;

-- One bounded frontier lookup per process-local group of clean sessions.
CREATE FUNCTION app.read_native_ram_frontiers(p_games uuid[])
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = ''
AS $$
BEGIN
  IF p_games IS NULL OR cardinality(p_games) NOT BETWEEN 1 AND 512
     OR array_ndims(p_games) <> 1 OR array_position(p_games,NULL) IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid RAM frontier batch';
  END IF;
  RETURN (SELECT coalesce(jsonb_object_agg(g.id, g.accepted_revision::text), '{}'::jsonb)
          FROM app.game g WHERE g.id = ANY(p_games));
END
$$;
REVOKE ALL ON FUNCTION app.read_native_ram_frontiers(uuid[]) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_native_ram_frontiers(uuid[]) TO service_role;

-- Filter before pagination and seat aggregation. The per-game claim still
-- arbitrates concurrent takeovers and checks the current game state.
CREATE OR REPLACE FUNCTION app.read_native_ai_worker_games(p_worker uuid, p_owned uuid[], p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE rows jsonb;
BEGIN
  IF p_worker IS NULL OR p_worker = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_after = '00000000-0000-0000-0000-000000000000'::uuid OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native AI game page';
  END IF;
  SELECT COALESCE(jsonb_agg(body ORDER BY id), '[]'::jsonb) INTO rows FROM (
    SELECT g.id, jsonb_build_object(
      'id', g.id,
      'matchId', g.match_id,
      'gameState', g.state,
      'acceptedRevision', g.accepted_revision::text,
      'contextId', (SELECT c.id FROM app.game_context c WHERE c.game_id = g.id ORDER BY c.id DESC LIMIT 1),
      'aiSeats', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
          'seatId', ms.id,
          'aiTier', ms.ai_tier,
          'bindingId', b.id,
          'epoch', b.binding_epoch::text,
          'grantId', cg.id,
          'secretRef', cg.grant_secret_ref
        ) ORDER BY ms.seat_index)
        FROM app.match_seat ms
        JOIN app.ai_runner_binding b ON b.match_seat_id = ms.id AND b.desired_state = 'running'
        JOIN app.controller_grant cg
          ON cg.binding_id = b.id
         AND cg.binding_epoch = b.binding_epoch
         AND cg.match_seat_id = ms.id
         AND cg.state = 'active'
         AND cg.delivery_state = 'delivered'
        WHERE ms.match_id = g.match_id AND ms.controller_kind = 'ai'
      ), '[]'::jsonb)
    ) AS body
    FROM app.game g
    JOIN app.match m ON m.id = g.match_id
    WHERE (p_after IS NULL OR g.id > p_after)
      AND (p_owned IS NULL OR g.id = ANY(p_owned))
      AND NOT EXISTS (
        SELECT FROM app.native_ai_driver_lease l
        WHERE l.game_id = g.id AND l.worker_id <> p_worker AND l.expires_at > statement_timestamp()
      )
      AND g.state IN ('reserved', 'active')
      AND m.state IN ('ready', 'active')
      AND m.availability = 'available'
      AND EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = g.match_id AND ms.controller_kind = 'ai'
      )
    ORDER BY g.id
    LIMIT p_limit + 1
  ) selected;
  RETURN app.native_bounded_work_page(rows, p_limit);
END $function$;
REVOKE ALL ON FUNCTION app.read_native_ai_worker_games(uuid,uuid[],uuid,integer)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_native_ai_worker_games(uuid,uuid[],uuid,integer) TO service_role;

COMMIT;
