BEGIN;

-- Discovery leases bound repeated scans. Individual commands still own their
-- transactional fences and AI games retain their separate driver leases.
CREATE TABLE app.supervisor_lease (
  domain text PRIMARY KEY,
  worker_id uuid NOT NULL,
  expires_at timestamptz NOT NULL
);
ALTER TABLE app.supervisor_lease ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.supervisor_lease FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.supervisor_lease FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.claim_supervisor_lease(p_domain text, p_worker uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
DECLARE
  checked_at timestamptz := clock_timestamp();
BEGIN
  IF p_worker IS NULL OR p_worker = '00000000-0000-0000-0000-000000000000'
     OR p_domain IS NULL OR p_domain NOT IN (
       'lifecycle', 'scheduled', 'matchmaking', 'ai_discovery',
       'ai_binding_normal', 'ai_binding_advanced', 'ai_limited_normal', 'ai_limited_advanced',
       'ai_cleanup_normal', 'ai_cleanup_advanced'
     ) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid supervisor claim';
  END IF;

  -- During an outage, cleanup may drain stops and deliver existing grants.
  -- It never prevents a healthy binding worker from claiming its own tier.
  IF p_domain IN ('ai_cleanup_normal', 'ai_cleanup_advanced') AND EXISTS (
    SELECT FROM app.supervisor_lease
    WHERE domain = replace(p_domain, 'ai_cleanup_', 'ai_binding_') AND expires_at > checked_at
  ) THEN
    RETURN false;
  END IF;

  -- Followers normally need only a read. The conflict predicate arbitrates
  -- concurrent first claims, renewals and takeovers after a process exits.
  IF EXISTS (SELECT FROM app.supervisor_lease
             WHERE domain = p_domain AND worker_id <> p_worker AND expires_at > checked_at) THEN
    RETURN false;
  END IF;
  INSERT INTO app.supervisor_lease AS prior(domain, worker_id, expires_at)
  VALUES (p_domain, p_worker, checked_at + interval '20 seconds')
  ON CONFLICT (domain) DO UPDATE
  SET worker_id = EXCLUDED.worker_id, expires_at = EXCLUDED.expires_at
  WHERE prior.worker_id = p_worker OR prior.expires_at <= checked_at;
  RETURN FOUND;
END
$$;
REVOKE ALL ON FUNCTION app.claim_supervisor_lease(text, uuid) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.claim_supervisor_lease(text, uuid) TO service_role;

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
